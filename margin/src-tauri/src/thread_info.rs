//! The Git state of a thread's working directory and its branch's pull request, for the
//! info panel in a chat pane. Every call returns what it could gather: a missing piece,
//! a failing command or a timeout leaves its fields empty instead of failing the whole.

use serde::Serialize;
use std::{
    collections::{BTreeSet, HashMap},
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

/// How long one Git command may take before the panel goes without its result.
const GIT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long `gh` may take; it talks to GitHub.
const GH_TIMEOUT: Duration = Duration::from_secs(8);
/// How long a pull request lookup is reused before `gh` runs again.
const PR_TTL: Duration = Duration::from_secs(60);

#[derive(Serialize, Default, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrInfo {
    pub number: u64,
    pub url: String,
    /// "open", "draft", "merged" or "closed".
    pub state: String,
}

#[derive(Serialize, Default, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadInfo {
    /// The checked-out branch, or the short commit SHA when HEAD is detached; None
    /// outside a Git repository.
    pub branch: Option<String>,
    pub detached: bool,
    /// The ref the branch is compared with, such as "origin/main"; None without one.
    pub base: Option<String>,
    /// Commits on HEAD since its merge-base with `base`.
    pub ahead: u32,
    /// Tracked files that differ from the merge-base (or HEAD without one), committed or not.
    pub files_changed: u32,
    pub added: u64,
    pub removed: u64,
    pub untracked: u32,
    pub pr: Option<PrInfo>,
}

/// The output of a command that finished successfully within `timeout`; None otherwise.
/// A command that overruns is killed.
pub fn run_with_timeout(mut command: Command, timeout: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Read on another thread, so a large output cannot fill the pipe and stall the child.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = stdout.read_to_end(&mut buffer);
        buffer
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    // A failed or killed command's output is not waited for: a grandchild could still
    // hold the pipe open.
    if !status?.success() {
        return None;
    }
    let output = reader.join().ok()?;
    Some(String::from_utf8_lossy(&output).trim_end().to_string())
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = crate::git::command(root).ok()?;
    command.args(args).env("GIT_OPTIONAL_LOCKS", "0");
    run_with_timeout(command, GIT_TIMEOUT)
}

/// Files, lines added and lines removed in `git diff --numstat` output. Binary files
/// ("-" counts) count as changed files without lines; a rename counts once.
pub fn parse_numstat(text: &str) -> (u32, u64, u64) {
    let mut files = BTreeSet::new();
    let (mut added, mut removed) = (0, 0);
    for line in text.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(plus), Some(minus), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        added += plus.parse::<u64>().unwrap_or(0);
        removed += minus.parse::<u64>().unwrap_or(0);
        files.insert(path.to_string());
    }
    (files.len() as u32, added, removed)
}

/// The repository's default branch to compare work with: origin/HEAD's target, then
/// main, then master (local branches first, then their origin copies).
pub fn default_base(root: &Path) -> Option<String> {
    if let Some(target) = git(
        root,
        &["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"],
    ) {
        if let Some(name) = target.strip_prefix("refs/remotes/") {
            if git(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{target}^{{commit}}"),
                ],
            )
            .is_some()
            {
                return Some(name.to_string());
            }
        }
    }
    for (reference, name) in [
        ("refs/heads/main", "main"),
        ("refs/heads/master", "master"),
        ("refs/remotes/origin/main", "origin/main"),
        ("refs/remotes/origin/master", "origin/master"),
    ] {
        if git(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{reference}^{{commit}}"),
            ],
        )
        .is_some()
        {
            return Some(name.to_string());
        }
    }
    None
}

/// The branch name, or the short SHA and true when HEAD is detached.
pub fn current_branch(root: &Path) -> Option<(String, bool)> {
    if let Some(name) = git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]) {
        return Some((name, false));
    }
    git(root, &["rev-parse", "--short", "HEAD"]).map(|sha| (sha, true))
}

/// The Git part of the thread info; `pr` stays None.
pub fn git_info(path: &Path) -> ThreadInfo {
    let mut info = ThreadInfo::default();
    if !path.is_dir() {
        return info;
    }
    let Some(root) = git(path, &["rev-parse", "--show-toplevel"]).map(PathBuf::from) else {
        return info;
    };
    let Some((branch, detached)) = current_branch(&root) else {
        return info;
    };
    info.branch = Some(branch);
    info.detached = detached;

    if let Some(status) = git(
        &root,
        &["status", "--porcelain=v1", "--untracked-files=all"],
    ) {
        info.untracked = status.lines().filter(|line| line.starts_with("??")).count() as u32;
    }
    // A branch with no commits yet has no base; its tracked files count against the empty tree.
    if git(
        &root,
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
    )
    .is_none()
    {
        if let Some(numstat) = git(&root, &["hash-object", "-t", "tree", "--stdin"])
            .and_then(|empty| git(&root, &["diff", "--numstat", &empty, "--"]))
        {
            (info.files_changed, info.added, info.removed) = parse_numstat(&numstat);
        }
        return info;
    }
    let base = default_base(&root);
    let merge_base = base
        .as_deref()
        .and_then(|base| git(&root, &["merge-base", base, "HEAD"]));
    if let Some(merge_base) = &merge_base {
        info.base = base;
        info.ahead = git(
            &root,
            &["rev-list", "--count", &format!("{merge_base}..HEAD")],
        )
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(0);
    }
    // The working tree against the merge-base covers commits and uncommitted changes.
    let from = merge_base.as_deref().unwrap_or("HEAD");
    if let Some(numstat) = git(&root, &["diff", "--numstat", "-M", from, "--"]) {
        (info.files_changed, info.added, info.removed) = parse_numstat(&numstat);
    }
    info
}

/// A pull request from `gh pr view --json number,url,state,isDraft` output.
pub fn parse_pr(json: &str) -> Option<PrInfo> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let state = match value["state"].as_str()?.to_ascii_uppercase().as_str() {
        "OPEN" if value["isDraft"].as_bool().unwrap_or(false) => "draft",
        "OPEN" => "open",
        "MERGED" => "merged",
        "CLOSED" => "closed",
        _ => return None,
    };
    Some(PrInfo {
        number: value["number"].as_u64()?,
        url: value["url"].as_str()?.to_string(),
        state: state.into(),
    })
}

/// The branch's pull request according to the `gh` at `gh`, or None when the repository
/// has no remote, or `gh` fails, is unauthenticated, times out or finds none.
pub fn pull_request(root: &Path, branch: &str, gh: &Path) -> Option<PrInfo> {
    if git(root, &["remote"]).is_none_or(|remotes| remotes.trim().is_empty()) {
        return None;
    }
    let mut command = Command::new(gh);
    command
        .current_dir(root)
        .args(["pr", "view", branch, "--json", "number,url,state,isDraft"])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    parse_pr(&run_with_timeout(command, GH_TIMEOUT)?)
}

/// Pull request lookups by repository root and branch, with when they ran.
type PrCache = HashMap<(PathBuf, String), (Instant, Option<PrInfo>)>;

static PR_CACHE: Mutex<Option<PrCache>> = Mutex::new(None);

/// `pull_request`, reusing a lookup younger than a minute unless `refresh` is set.
pub fn cached_pull_request(root: &Path, branch: &str, gh: &Path, refresh: bool) -> Option<PrInfo> {
    let key = (root.to_path_buf(), branch.to_string());
    if !refresh {
        let cache = PR_CACHE.lock().unwrap();
        if let Some((at, pr)) = cache.as_ref().and_then(|cache| cache.get(&key)) {
            if at.elapsed() < PR_TTL {
                return pr.clone();
            }
        }
    }
    let pr = pull_request(root, branch, gh);
    PR_CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(key, (Instant::now(), pr.clone()));
    pr
}

/// Everything the panel shows for `path`, with the pull request looked up through `gh`
/// (None skips it) alongside the Git commands. `refresh_pr` bypasses the minute-long cache.
pub fn thread_info_with(path: &Path, gh: Option<&Path>, refresh_pr: bool) -> ThreadInfo {
    let mut info = git_info(path);
    if let (Some(branch), false, Some(gh)) = (&info.branch, info.detached, gh) {
        if let Some(root) = git(path, &["rev-parse", "--show-toplevel"]) {
            info.pr = cached_pull_request(Path::new(&root), branch, gh, refresh_pr);
        }
    }
    info
}

/// `thread_info_with` the `gh` on the user's PATH, if any.
pub fn thread_info(path: &Path, refresh_pr: bool) -> ThreadInfo {
    let gh = crate::harness::executable("gh").ok();
    thread_info_with(path, gh.as_deref(), refresh_pr)
}
