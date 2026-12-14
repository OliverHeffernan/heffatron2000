use margin_core::{
    git,
    thread_info::{self, ThreadInfo},
};
use std::{fs, path::Path};

fn run(root: &Path, args: &[&str]) {
    git::output(root, args).unwrap();
}

fn repository(root: &Path, branch: &str) {
    fs::create_dir_all(root).unwrap();
    run(root, &["init", "-b", branch]);
    run(root, &["config", "user.name", "Margin test"]);
    run(root, &["config", "user.email", "test@example.invalid"]);
    run(root, &["config", "core.autocrlf", "false"]);
    fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    run(root, &["add", "."]);
    run(root, &["commit", "-m", "base"]);
}

fn commit(root: &Path, file: &str, text: &str) {
    fs::write(root.join(file), text).unwrap();
    run(root, &["add", "."]);
    run(root, &["commit", "-m", file]);
}

#[test]
fn numstat_counts_lines_binaries_and_renames() {
    let text = "3\t1\tsrc/a.rs\n-\t-\timage.png\n0\t0\told.txt => new.txt\n10\t2\tsrc/a.rs\n\n";
    assert_eq!(thread_info::parse_numstat(text), (3, 13, 3));
    assert_eq!(thread_info::parse_numstat(""), (0, 0, 0));
}

#[test]
fn outside_a_repository_and_missing_folders_show_nothing() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(thread_info::git_info(dir.path()), ThreadInfo::default());
    assert_eq!(
        thread_info::git_info(&dir.path().join("missing")),
        ThreadInfo::default()
    );
}

#[test]
fn clean_default_branch_has_a_branch_and_no_delta() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    repository(&repo, "main");
    let info = thread_info::git_info(&repo);
    assert_eq!(info.branch.as_deref(), Some("main"));
    assert!(!info.detached);
    assert_eq!(info.base.as_deref(), Some("main"));
    assert_eq!(
        (info.ahead, info.files_changed, info.added, info.removed),
        (0, 0, 0, 0)
    );
    assert_eq!(info.untracked, 0);
}

#[test]
fn branch_delta_covers_commits_ahead_and_uncommitted_changes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    repository(&repo, "main");
    run(&repo, &["checkout", "-b", "margin/task-1"]);
    commit(&repo, "b.txt", "x\ny\n");
    commit(&repo, "c.txt", "z\n");
    // Unstaged: one line removed, one added; staged: a new line in another file.
    fs::write(repo.join("a.txt"), "one\nTWO\n").unwrap();
    fs::write(repo.join("c.txt"), "z\nw\n").unwrap();
    run(&repo, &["add", "c.txt"]);
    fs::create_dir(repo.join("new")).unwrap();
    fs::write(repo.join("new/u1.txt"), "u").unwrap();
    fs::write(repo.join("new/u2.txt"), "u").unwrap();

    let info = thread_info::git_info(&repo);
    assert_eq!(info.branch.as_deref(), Some("margin/task-1"));
    assert_eq!(info.base.as_deref(), Some("main"));
    assert_eq!(info.ahead, 2);
    // a.txt (+1 −2), b.txt (+2), c.txt (+2).
    assert_eq!((info.files_changed, info.added, info.removed), (3, 5, 2));
    assert_eq!(info.untracked, 2);
    assert_eq!(info.pr, None);
}

#[test]
fn work_in_a_linked_worktree_compares_with_the_main_branch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    repository(&repo, "main");
    let worktree = dir.path().join("wt");
    run(
        &repo,
        &[
            "worktree",
            "add",
            "-b",
            "margin/task-2",
            worktree.to_str().unwrap(),
        ],
    );
    commit(&worktree, "b.txt", "x\n");
    commit(&repo, "main-only.txt", "m\n");
    let info = thread_info::git_info(&worktree);
    assert_eq!(info.branch.as_deref(), Some("margin/task-2"));
    assert_eq!(info.ahead, 1);
    assert_eq!((info.files_changed, info.added, info.removed), (1, 1, 0));
    // A subfolder of the checkout reports the same.
    fs::create_dir(worktree.join("sub")).unwrap();
    fs::write(worktree.join("sub/x.txt"), "x").unwrap();
    let nested = thread_info::git_info(&worktree.join("sub"));
    assert_eq!(nested.branch.as_deref(), Some("margin/task-2"));
    assert_eq!(nested.untracked, 1);
}

#[test]
fn base_prefers_origin_head_then_main_then_master() {
    let dir = tempfile::tempdir().unwrap();

    let master = dir.path().join("master");
    repository(&master, "master");
    assert_eq!(
        thread_info::default_base(&master).as_deref(),
        Some("master")
    );

    let other = dir.path().join("other");
    repository(&other, "trunk");
    assert_eq!(thread_info::default_base(&other), None);
    let info = thread_info::git_info(&other);
    assert_eq!(info.base, None);
    assert_eq!(info.ahead, 0);
    // Without a base the delta is the uncommitted work.
    fs::write(other.join("a.txt"), "one\n").unwrap();
    let info = thread_info::git_info(&other);
    assert_eq!((info.files_changed, info.added, info.removed), (1, 0, 2));

    // A clone's origin/HEAD wins over a local main.
    let upstream = dir.path().join("upstream");
    repository(&upstream, "develop");
    run(&upstream, &["branch", "main"]);
    let clone = dir.path().join("clone");
    run(
        dir.path(),
        &[
            "clone",
            "-q",
            upstream.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    run(&clone, &["branch", "main", "origin/main"]);
    assert_eq!(
        thread_info::default_base(&clone).as_deref(),
        Some("origin/develop")
    );
}

#[test]
fn detached_head_shows_the_short_sha() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    repository(&repo, "main");
    commit(&repo, "b.txt", "b\n");
    run(&repo, &["checkout", "-q", "--detach", "HEAD~1"]);
    let short = git::text(&repo, &["rev-parse", "--short", "HEAD"]).unwrap();
    let info = thread_info::git_info(&repo);
    assert_eq!(info.branch.as_deref(), Some(short.as_str()));
    assert!(info.detached);
    assert_eq!(info.ahead, 0);
}

#[test]
fn unborn_branch_shows_its_name_and_untracked_files() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir(&repo).unwrap();
    run(&repo, &["init", "-b", "fresh"]);
    fs::write(repo.join("x.txt"), "x").unwrap();
    let info = thread_info::git_info(&repo);
    assert_eq!(info.branch.as_deref(), Some("fresh"));
    assert_eq!(info.untracked, 1);
    assert_eq!(info.files_changed, 0);
}

#[test]
fn pull_request_json_maps_states() {
    let pr = |state: &str, draft: bool| {
        thread_info::parse_pr(&format!(
            r#"{{"number":12,"url":"https://github.com/o/r/pull/12","state":"{state}","isDraft":{draft}}}"#
        ))
        .map(|pr| pr.state)
    };
    assert_eq!(pr("OPEN", false).as_deref(), Some("open"));
    assert_eq!(pr("OPEN", true).as_deref(), Some("draft"));
    assert_eq!(pr("MERGED", false).as_deref(), Some("merged"));
    assert_eq!(pr("CLOSED", false).as_deref(), Some("closed"));
    assert_eq!(pr("WEIRD", false), None);
    assert_eq!(thread_info::parse_pr("no pull requests found"), None);
    assert_eq!(thread_info::parse_pr("{}"), None);
}

#[cfg(unix)]
fn fake_gh(dir: &Path, name: &str, script: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn pull_request_comes_from_gh_and_is_omitted_when_gh_fails() {
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("tools");
    fs::create_dir(&tools).unwrap();
    let repo = dir.path().join("repo");
    repository(&repo, "main");
    run(&repo, &["checkout", "-q", "-b", "feature"]);
    let log = dir.path().join("gh.log");
    let working = fake_gh(
        &tools,
        "gh-ok",
        &format!(
            r#"echo "$@" >> '{}'
echo '{{"number":123,"url":"https://github.com/o/r/pull/123","state":"OPEN","isDraft":true}}'"#,
            log.display()
        ),
    );
    let failing = fake_gh(&tools, "gh-fail", "echo 'not logged in' >&2; exit 1");
    let missing = tools.join("gh-missing");

    // No remote: gh is never asked.
    let info = thread_info::thread_info_with(&repo, Some(&working), true);
    assert_eq!(info.pr, None);
    assert_eq!(info.branch.as_deref(), Some("feature"));
    assert!(!log.exists());

    run(
        &repo,
        &["remote", "add", "origin", "https://example.invalid/o/r.git"],
    );
    let expected = thread_info::PrInfo {
        number: 123,
        url: "https://github.com/o/r/pull/123".into(),
        state: "draft".into(),
    };
    let info = thread_info::thread_info_with(&repo, Some(&working), true);
    assert_eq!(info.pr, Some(expected.clone()));
    assert_eq!(
        fs::read_to_string(&log).unwrap().trim(),
        "pr view feature --json number,url,state,isDraft"
    );
    // Within the minute the lookup is reused, even with another gh.
    let info = thread_info::thread_info_with(&repo, Some(&failing), false);
    assert_eq!(info.pr, Some(expected));
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), 1);

    // A failing, missing or absent gh leaves the rest of the info intact.
    for gh in [Some(failing.as_path()), Some(missing.as_path())] {
        let info = thread_info::thread_info_with(&repo, gh, true);
        assert_eq!(info.pr, None);
        assert_eq!(info.branch.as_deref(), Some("feature"));
        assert_eq!(info.base.as_deref(), Some("main"));
    }
    let info = thread_info::thread_info_with(&repo, None, true);
    assert_eq!(info.pr, None);
    assert_eq!(info.branch.as_deref(), Some("feature"));

    // Detached HEAD has no branch to look up.
    run(&repo, &["checkout", "-q", "--detach"]);
    let before = fs::read_to_string(&log).unwrap();
    let info = thread_info::thread_info_with(&repo, Some(&working), true);
    assert_eq!(info.pr, None);
    assert_eq!(fs::read_to_string(&log).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn slow_commands_time_out() {
    let mut command = std::process::Command::new("/bin/sh");
    command.args(["-c", "sleep 5; echo late"]);
    let started = std::time::Instant::now();
    let output = thread_info::run_with_timeout(command, std::time::Duration::from_millis(200));
    assert_eq!(output, None);
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}
