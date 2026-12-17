use crate::model::{id, now, Branch, ChangedFile, CheckoutIdentity, Hunk, Snapshot};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const MAX_FILE: u64 = 256 * 1024;
const MAX_DIFF: usize = 512 * 1024;

/// What creating a worktree or a branch from a repository with no commits says.
pub const NO_COMMITS: &str =
    "This repository has no commits yet; make a first commit to use a new worktree or another branch.";

/// The checked-out branch's ref when it has no commits yet (as after `git init`), so
/// its ref does not exist. None on a branch with commits, a detached HEAD or outside Git.
pub fn unborn_branch(root: &Path) -> Option<String> {
    let reference = text(root, &["symbolic-ref", "--quiet", "HEAD"]).ok()?;
    let born = text(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).is_ok();
    (!born && !reference.is_empty()).then_some(reference)
}

/// The empty tree's object name in this repository's hash format. Diffs against it
/// show every tracked file as added: the base for work on a branch with no commits.
pub fn empty_tree(root: &Path) -> Result<String, String> {
    // Without -w nothing is written; Git knows the empty tree without storing it.
    text(root, &["hash-object", "-t", "tree", "--stdin"])
}

/// The commit `reference` points to, or the empty tree when it is the checked-out
/// branch and has no commits yet.
pub fn resolve_base(root: &Path, reference: &str) -> Result<String, String> {
    if unborn_branch(root).is_some_and(|branch| reference == "HEAD" || reference == branch) {
        return empty_tree(root);
    }
    text(
        root,
        &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
    )
}

/// Real branch refs already available locally, plus the checked-out branch when it has
/// no commits yet, so a chat can work on it. Never contacts a remote.
pub fn list_branches(root: &Path) -> Result<Vec<Branch>, String> {
    let refs = text(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)%09%(symref)%09%(objecttype)",
            "refs/heads/",
            "refs/remotes/",
        ],
    )?;
    let mut branches: Vec<Branch> = refs
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let reference = fields.next()?;
            if !fields.next()?.is_empty() || fields.next()? != "commit" {
                return None;
            }
            Some(Branch {
                name: reference
                    .strip_prefix("refs/heads/")
                    .or_else(|| reference.strip_prefix("refs/remotes/"))?
                    .into(),
                r#ref: reference.into(),
            })
        })
        .collect();
    if let Some(reference) = unborn_branch(root) {
        if let Some(name) = reference.strip_prefix("refs/heads/") {
            branches.insert(
                0,
                Branch {
                    name: name.into(),
                    r#ref: reference.clone(),
                },
            );
        }
    }
    Ok(branches)
}

pub fn compare_branch(root: &Path, base_ref: &str) -> Result<Snapshot, String> {
    if !list_branches(root)?
        .iter()
        .any(|branch| branch.r#ref == base_ref)
    {
        return Err("Select an existing local or remote-tracking branch ref.".into());
    }
    // Pin the validated ref to a commit so a concurrent ref update cannot mix bases.
    // The checked-out branch with no commits yet compares with the empty tree.
    capture(root, &resolve_base(root, base_ref)?)
}

pub fn command(root: &Path) -> Result<Command, String> {
    let executable = crate::harness::executable("git")?;
    let mut cmd = Command::new(executable);
    cmd.current_dir(root)
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        // Task worktrees live deep under %APPDATA%, so repository files easily pass
        // Windows' 260-character limit. Other platforms ignore this setting.
        .args(["-c", "core.longpaths=true"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}

pub fn output(root: &Path, args: &[&str]) -> Result<Output, String> {
    let result = command(root)?
        .args(args)
        .output()
        .map_err(|e| format!("Could not run Git: {e}"))?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_string());
    }
    Ok(result)
}
pub fn text(root: &Path, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&output(root, args)?.stdout)
        .trim_end()
        .to_string())
}

pub fn create_worktree(
    repo: &str,
    destination: &Path,
    branch: &str,
    hooks: &Path,
) -> Result<(String, String), String> {
    create_worktree_from(repo, destination, branch, hooks, None)
}

pub fn create_worktree_from(
    repo: &str,
    destination: &Path,
    branch: &str,
    hooks: &Path,
    base_ref: Option<&str>,
) -> Result<(String, String), String> {
    let path =
        fs::canonicalize(repo).map_err(|e| format!("Open an existing project folder: {e}"))?;
    let root = project_root(&path)?;
    if let Some(reference) = base_ref {
        validate_branch(&root, reference)?;
    }
    let commit = text(
        &root,
        &[
            "rev-parse",
            "--verify",
            &format!("{}^{{commit}}", base_ref.unwrap_or("HEAD")),
        ],
    )
    .map_err(|_| NO_COMMITS.to_string())?;
    fs::create_dir_all(hooks).map_err(|e| e.to_string())?;
    let result = command(&path)?
        .arg("-c")
        .arg(format!("core.hooksPath={}", hooks.display()))
        .args(["worktree", "add", "-b", branch])
        .arg(destination)
        .arg(&commit)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).to_string());
    }
    Ok((root.to_string_lossy().into(), commit))
}

pub fn project_root(path: &Path) -> Result<PathBuf, String> {
    let root = text(path, &["rev-parse", "--show-toplevel"])?;
    fs::canonicalize(root).map_err(|e| e.to_string())
}

pub fn checkout_identity(root: &Path) -> Result<CheckoutIdentity, String> {
    let canonical = |args: &[&str]| -> Result<String, String> {
        Ok(fs::canonicalize(text(root, args)?)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .into())
    };
    Ok(CheckoutIdentity {
        git_dir: canonical(&["rev-parse", "--absolute-git-dir"])?,
        common_dir: canonical(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?,
    })
}

pub fn validate_branch(root: &Path, reference: &str) -> Result<(), String> {
    if !list_branches(root)?
        .iter()
        .any(|branch| branch.r#ref == reference)
    {
        return Err("Select an existing local or remote-tracking branch ref.".into());
    }
    Ok(())
}

pub fn branch_checkouts(repo: &Path, reference: &str) -> Result<Vec<PathBuf>, String> {
    if !reference.starts_with("refs/heads/") {
        return Ok(vec![]);
    }
    Ok(checkouts(repo)?
        .into_iter()
        .filter(|(_, branch)| branch == reference)
        .map(|(path, _)| path)
        .collect())
}

/// Every registered checkout that is on a branch, with that branch's ref.
/// NUL-delimited porcelain preserves spaces, newlines and Git's quoted-path characters.
pub fn checkouts(repo: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let bytes = output(repo, &["worktree", "list", "--porcelain", "-z"])?.stdout;
    let listing =
        String::from_utf8(bytes).map_err(|_| "A checkout path is not UTF-8.".to_string())?;
    let mut checkouts = Vec::new();
    let mut path = None;
    let mut branch = None;
    for field in listing.split('\0') {
        if field.is_empty() {
            if let (Some(path), Some(branch)) = (path.take(), branch.take()) {
                checkouts.push((PathBuf::from(path), branch));
            }
        } else if let Some(value) = field.strip_prefix("worktree ") {
            path = Some(value.to_owned());
        } else if let Some(value) = field.strip_prefix("branch ") {
            branch = Some(value.to_owned());
        }
    }
    Ok(checkouts)
}

/// One registered checkout of a repository, as `git worktree list` gives it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Worktree {
    pub path: String,
    /// The commit it has checked out; None in a repository with no commits.
    pub head: Option<String>,
    /// The branch's short name, such as `main`; None when detached.
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    pub locked: bool,
    /// The repository's main checkout, which is listed first.
    pub main: bool,
}

/// Every registered checkout of the repository at `repo`, the main one first.
pub fn worktrees(repo: &Path) -> Result<Vec<Worktree>, String> {
    let bytes = output(repo, &["worktree", "list", "--porcelain", "-z"])?.stdout;
    let listing =
        String::from_utf8(bytes).map_err(|_| "A checkout path is not UTF-8.".to_string())?;
    let mut list: Vec<Worktree> = Vec::new();
    let mut current: Option<Worktree> = None;
    for field in listing.split('\0') {
        if let Some(path) = field.strip_prefix("worktree ") {
            list.extend(current.take());
            current = Some(Worktree {
                path: path.into(),
                head: None,
                branch: None,
                detached: false,
                bare: false,
                locked: false,
                main: list.is_empty(),
            });
            continue;
        }
        let Some(item) = current.as_mut() else {
            continue;
        };
        if let Some(head) = field.strip_prefix("HEAD ") {
            item.head = Some(head.into()).filter(|head: &String| head.chars().any(|c| c != '0'));
        } else if let Some(branch) = field.strip_prefix("branch ") {
            item.branch = Some(branch.strip_prefix("refs/heads/").unwrap_or(branch).into());
        } else if field == "detached" {
            item.detached = true;
        } else if field == "bare" {
            item.bare = true;
        } else if field == "locked" || field.starts_with("locked ") {
            item.locked = true;
        }
    }
    list.extend(current);
    Ok(list)
}

/// The local branch a checkout has checked out, such as `refs/heads/main`, or None
/// when its HEAD is detached.
pub fn head_branch(root: &Path) -> Option<String> {
    text(root, &["symbolic-ref", "--quiet", "HEAD"])
        .ok()
        .filter(|reference| reference.starts_with("refs/heads/"))
}

/// Must be a registered checkout in this repository, still on the requested local branch.
pub fn validate_checkout(
    repo: &Path,
    checkout: &Path,
    reference: &str,
) -> Result<(PathBuf, CheckoutIdentity), String> {
    let root = fs::canonicalize(checkout).map_err(|e| e.to_string())?;
    let identity = checkout_identity(&root)?;
    if project_root(&root)? != root
        || identity.common_dir != checkout_identity(repo)?.common_dir
        || text(&root, &["symbolic-ref", "--quiet", "HEAD"])? != reference
        || !branch_checkouts(repo, reference)?
            .iter()
            .any(|path| fs::canonicalize(path).ok().as_ref() == Some(&root))
    {
        return Err(
            "This checkout is no longer registered on the selected branch in this project.".into(),
        );
    }
    Ok((root, identity))
}

fn nul_paths(bytes: &[u8]) -> Result<Vec<String>, String> {
    bytes
        .split(|b| *b == 0)
        .filter(|b| !b.is_empty())
        .map(|b| {
            String::from_utf8(b.to_vec()).map_err(|_| {
                "A filename is not UTF-8; this project cannot be snapshotted yet.".into()
            })
        })
        .collect()
}

/// Includes ignored-by-default exclusions, file modes, staged content, and symlink targets.
/// Ignored dependencies and external services are outside this source fingerprint.
pub fn fingerprint(root: &Path) -> Result<String, String> {
    let mut hasher = Sha256::new();
    // A branch with no commits yet has no HEAD commit; its first commit changes this.
    match output(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]) {
        Ok(head) => hasher.update(head.stdout),
        Err(_) => hasher.update(b"unborn"),
    }
    hasher.update(output(root, &["diff", "--cached", "--raw", "-z", "--no-ext-diff"])?.stdout);
    // HEAD and the staged diff pin down the index, so files that match the index add
    // nothing; only the ones that differ from it, and untracked ones, are read. Reading
    // every file made each command the agent ran take seconds in a large checkout.
    // `--no-optional-locks` keeps status from writing the index while the agent uses Git.
    let status = output(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=none",
        ],
    )?;
    let mut paths: Vec<String> = nul_paths(&status.stdout)?
        .into_iter()
        // "XY path": X is the index against HEAD, already in the staged diff; Y is the
        // checkout against the index, and "??" an untracked file.
        .filter(|entry| entry.len() > 3 && (entry.as_bytes()[1] != b' ' || entry.starts_with("??")))
        .map(|entry| entry[3..].to_string())
        .collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        hasher.update((path.len() as u64).to_le_bytes());
        hasher.update(path.as_bytes());
        let full = root.join(&path);
        match fs::symlink_metadata(&full) {
            Ok(meta) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    hasher.update(meta.permissions().mode().to_le_bytes());
                }
                if meta.file_type().is_symlink() {
                    hasher.update(b"symlink");
                    hasher.update(
                        fs::read_link(&full)
                            .map_err(|e| e.to_string())?
                            .to_string_lossy()
                            .as_bytes(),
                    );
                } else if meta.is_file() {
                    hasher.update(meta.len().to_le_bytes());
                    let mut file = fs::File::open(&full)
                        .map_err(|e| format!("Cannot snapshot {path}: {e}"))?;
                    let mut buffer = [0; 65536];
                    loop {
                        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
                        if count == 0 {
                            break;
                        }
                        hasher.update(&buffer[..count]);
                    }
                } else {
                    // Gitlinks/submodules are visible in the inventory, not treated as ordinary files.
                    hasher.update(b"directory");
                    if let Ok(head) = text(&full, &["rev-parse", "HEAD"]) {
                        hasher.update(head.as_bytes());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => hasher.update(b"deleted"),
            Err(e) => return Err(format!("Cannot inspect {path}: {e}")),
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn capture(root: &Path, base: &str) -> Result<Snapshot, String> {
    let before = fingerprint(root)?;
    let mut files = BTreeMap::<String, (String, bool)>::new();
    let changes = nul_paths(
        &output(
            root,
            &[
                "diff",
                "--name-status",
                "-z",
                "--no-renames",
                "--no-ext-diff",
                base,
                "--",
            ],
        )?
        .stdout,
    )?;
    for pair in changes.chunks_exact(2) {
        files.insert(pair[1].clone(), (pair[0].clone(), false));
    }
    for path in
        nul_paths(&output(root, &["ls-files", "--others", "--exclude-standard", "-z"])?.stdout)?
    {
        files.insert(path, ("A".into(), true));
    }
    // Sizes in the base, read in one call: asking Git once per file started thousands of
    // processes when a turn left many untracked files, which took minutes on Windows.
    let mut old_sizes = HashMap::<String, u64>::new();
    if !files.is_empty() {
        let tree = output(root, &["ls-tree", "-r", "-l", "-z", base])?.stdout;
        for entry in nul_paths(&tree)? {
            if let Some((meta, path)) = entry.split_once('\t') {
                if let Some(size) = meta.split_whitespace().nth(3).and_then(|s| s.parse().ok()) {
                    old_sizes.insert(path.to_string(), size);
                }
            }
        }
    }
    let mut snapshot = Snapshot {
        id: id(),
        created_at: now(),
        fingerprint: before.clone(),
        base_commit: base.into(),
        diff: String::new(),
        hunks: vec![],
        files: vec![],
        stale: false,
    };
    for (path, (status, untracked)) in files {
        let full = root.join(&path);
        let metadata = fs::symlink_metadata(&full).ok();
        let old_size = old_sizes.get(&path).copied().unwrap_or(0);
        let size = metadata
            .as_ref()
            .map(|m| m.len())
            .unwrap_or(0)
            .max(old_size);
        let mut omitted = size > MAX_FILE || snapshot.diff.len() >= MAX_DIFF;
        let mut binary = false;
        let mut patch = String::new();
        if !omitted {
            if untracked {
                // Never follow an untracked symlink outside the selected project.
                let bytes = if metadata
                    .as_ref()
                    .is_some_and(|m| m.file_type().is_symlink())
                {
                    fs::read_link(&full)
                        .map_err(|e| e.to_string())?
                        .to_string_lossy()
                        .as_bytes()
                        .to_vec()
                } else {
                    fs::read(&full).map_err(|e| e.to_string())?
                };
                binary = bytes.contains(&0) || std::str::from_utf8(&bytes).is_err();
                if !binary {
                    let content = String::from_utf8_lossy(&bytes);
                    let mode = if metadata
                        .as_ref()
                        .is_some_and(|m| m.file_type().is_symlink())
                    {
                        "120000"
                    } else {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            if metadata
                                .as_ref()
                                .is_some_and(|m| m.permissions().mode() & 0o111 != 0)
                            {
                                "100755"
                            } else {
                                "100644"
                            }
                        }
                        #[cfg(not(unix))]
                        {
                            "100644"
                        }
                    };
                    patch = format!("diff --git a/{path} b/{path}\nnew file mode {mode}\n--- /dev/null\n+++ b/{path}\n");
                    if !content.is_empty() {
                        patch.push_str(&format!("@@ -0,0 +1,{} @@\n", content.lines().count()));
                        for line in content.split_inclusive('\n') {
                            patch.push('+');
                            patch.push_str(line);
                        }
                        if !content.ends_with('\n') {
                            patch.push('\n');
                            patch.push_str("\\ No newline at end of file\n");
                        }
                    }
                }
            } else {
                let bytes = output(
                    root,
                    &[
                        "diff",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--no-renames",
                        "--unified=3",
                        base,
                        "--",
                        &path,
                    ],
                )?
                .stdout;
                patch = match String::from_utf8(bytes) {
                    Ok(patch) => patch,
                    Err(_) => {
                        binary = true;
                        format!("diff --git a/{path} b/{path}\n[Non-UTF-8 content omitted]\n")
                    }
                };
                binary |= patch
                    .lines()
                    .any(|line| line.starts_with("Binary files ") || line == "GIT binary patch");
            }
            if snapshot.diff.len() + patch.len() > MAX_DIFF {
                omitted = true;
                patch.clear();
            }
        }
        if !omitted && !binary {
            for block in split_hunks(&patch) {
                let header = block
                    .lines()
                    .next()
                    .unwrap_or("File metadata changed")
                    .to_string();
                snapshot.hunks.push(Hunk {
                    id: format!("h{}", snapshot.hunks.len() + 1),
                    file: path.clone(),
                    header,
                    diff: block,
                });
            }
        }
        if omitted {
            patch = format!(
                "diff --git a/{path} b/{path}\n[Content omitted: file or diff size limit]\n"
            );
        }
        if binary && untracked {
            patch = format!("diff --git a/{path} b/{path}\n[Untracked binary file]\n");
        }
        snapshot.diff.push_str(&patch);
        snapshot.files.push(ChangedFile {
            path,
            status,
            untracked,
            binary,
            omitted,
        });
    }
    if fingerprint(root)? != before {
        return Err("Files changed while the snapshot was being captured. Wait for edits to finish, then capture again.".into());
    }
    Ok(snapshot)
}

fn split_hunks(patch: &str) -> Vec<String> {
    let mut blocks = Vec::<String>::new();
    for line in patch.split_inclusive('\n') {
        if line.starts_with("@@ ") {
            blocks.push(String::new());
        }
        if let Some(last) = blocks.last_mut() {
            last.push_str(line);
        }
    }
    if blocks.is_empty() && !patch.trim().is_empty() {
        blocks.push(patch.into());
    }
    blocks
}

pub fn contained_file(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let full = fs::canonicalize(root.join(relative)).map_err(|e| e.to_string())?;
    if !full.starts_with(root) || !full.is_file() {
        return Err("Only existing files inside this task worktree can be opened.".into());
    }
    Ok(full)
}
