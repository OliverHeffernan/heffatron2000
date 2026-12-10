use margin_core::git;
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

fn git_run(root: &Path, args: &[&str]) {
    let result = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
fn repository() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    git_run(root.path(), &["init"]);
    git_run(root.path(), &["config", "core.autocrlf", "false"]);
    git_run(root.path(), &["config", "user.name", "Margin test"]);
    git_run(
        root.path(),
        &["config", "user.email", "test@example.invalid"],
    );
    fs::write(root.path().join("policy.ts"), "export const limit = 2;\n").unwrap();
    fs::write(root.path().join("deleted.ts"), "remove me\n").unwrap();
    git_run(root.path(), &["add", "."]);
    git_run(root.path(), &["commit", "-m", "Initial fixture"]);
    root
}

#[test]
fn snapshots_include_staged_unstaged_deleted_untracked_and_omitted_content() {
    let repo = repository();
    let root = repo.path();
    let base = git::text(root, &["rev-parse", "HEAD"]).unwrap();
    assert!(git::capture(root, &base).unwrap().files.is_empty());
    fs::write(root.join("policy.ts"), "export const limit = 3;\n").unwrap();
    git_run(root, &["add", "policy.ts"]);
    fs::write(
        root.join("policy.ts"),
        "export const limit = 3;\nexport const methods = ['GET'];  \r\n// Binary files are valid source text too  \n",
    )
    .unwrap();
    fs::remove_file(root.join("deleted.ts")).unwrap();
    fs::write(
        root.join("new café.ts"),
        "export const readOnly = true;  \r\n// Preserve trailing spaces  ",
    )
    .unwrap();
    fs::write(root.join("image.bin"), [0, 1, 2, 3]).unwrap();
    fs::write(root.join("large.txt"), vec![b'a'; 300_000]).unwrap();
    let snapshot = git::capture(root, &base).unwrap();
    assert_eq!(snapshot.files.len(), 5);
    assert!(snapshot.diff.contains("+export const limit = 3;"));
    assert!(snapshot.diff.contains("+export const methods = ['GET'];"));
    assert!(snapshot.hunks.iter().any(|h| h.file == "policy.ts"
        && h.diff.contains("+export const methods = ['GET'];  \r\n")
        && h.diff
            .contains("+// Binary files are valid source text too  \n")));
    assert!(snapshot.hunks.iter().any(|h| h.file == "new café.ts"
        && h.diff.contains("+export const readOnly = true;  \r\n")
        && h.diff
            .contains("+// Preserve trailing spaces  \n\\ No newline at end of file\n")));
    assert!(snapshot.diff.contains("-remove me"));
    assert!(snapshot
        .hunks
        .iter()
        .any(|h| h.file == "new café.ts" && h.diff.contains("+export const readOnly = true;")));
    assert!(snapshot
        .files
        .iter()
        .any(|f| f.path == "image.bin" && f.binary));
    assert!(snapshot
        .files
        .iter()
        .any(|f| f.path == "large.txt" && f.omitted));
    assert!(!snapshot
        .hunks
        .iter()
        .any(|h| h.file == "image.bin" || h.file == "large.txt"));
    fs::write(root.join("new café.ts"), "changed after review\n").unwrap();
    assert_ne!(snapshot.fingerprint, git::fingerprint(root).unwrap());
    assert!(
        snapshot.diff.contains("+export const readOnly = true;"),
        "saved code is immutable"
    );
    assert!(git::contained_file(root, "../outside.txt").is_err());
}

/// The fingerprint reads only files Git reports as differing from the index, so every
/// kind of change must still move it, and undoing a change must restore it.
#[test]
fn fingerprint_follows_the_checkout_content_not_file_times() {
    let repo = repository();
    let root = repo.path();
    let clean = git::fingerprint(root).unwrap();
    let mut seen = vec![clean.clone()];
    let mut changed = |label: &str| {
        let now = git::fingerprint(root).unwrap();
        assert!(
            !seen.contains(&now),
            "{label} did not change the fingerprint"
        );
        seen.push(now);
    };
    fs::write(root.join("policy.ts"), "export const limit = 3;\n").unwrap();
    changed("editing a tracked file");
    // Staged and then edited again: the staged copy and the checkout's copy both count.
    git_run(root, &["add", "policy.ts"]);
    changed("staging the edit");
    fs::write(root.join("policy.ts"), "export const limit = 4;\n").unwrap();
    changed("editing the staged file");
    fs::write(root.join("café notes.md"), "draft\n").unwrap();
    changed("adding an untracked file");
    fs::remove_file(root.join("deleted.ts")).unwrap();
    changed("deleting a tracked file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(root.join("run.sh"), "echo hi\n").unwrap();
        changed("adding a script");
        fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        changed("making the script executable");
        fs::remove_file(root.join("run.sh")).unwrap();
    }

    // Undoing every change gives the clean fingerprint back, even though the files'
    // times changed and Git's index no longer matches their stat data.
    fs::remove_file(root.join("café notes.md")).unwrap();
    git_run(root, &["reset", "-q", "--hard"]);
    fs::write(root.join("policy.ts"), "export const limit = 2;\n").unwrap();
    assert_eq!(git::fingerprint(root).unwrap(), clean);
}

#[test]
fn worktrees_preserve_dirty_original_and_do_not_run_project_hooks() {
    let repo = repository();
    let location = tempfile::tempdir().unwrap();
    fs::write(
        repo.path().join("policy.ts"),
        "original checkout has user edits\n",
    )
    .unwrap();
    let hooks = location.path().join("project-hooks");
    fs::create_dir(&hooks).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = hooks.join("post-checkout");
        fs::write(&hook, "#!/bin/sh\ntouch \"$(dirname \"$0\")/executed\"\n").unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        git_run(
            repo.path(),
            &["config", "core.hooksPath", hooks.to_str().unwrap()],
        );
    }
    let worktree = location.path().join("task café with spaces");
    let (root, commit) = git::create_worktree(
        repo.path().to_str().unwrap(),
        &worktree,
        "margin/fixture",
        &location.path().join("no-hooks"),
    )
    .unwrap();
    assert!(Path::new(&root).is_absolute());
    assert_eq!(commit.len(), 40);
    assert!(!hooks.join("executed").exists());
    assert_eq!(
        fs::read_to_string(worktree.join("policy.ts")).unwrap(),
        "export const limit = 2;\n"
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("policy.ts")).unwrap(),
        "original checkout has user edits\n"
    );
    fs::write(worktree.join("policy.ts"), "task-only edit\n").unwrap();
    assert_ne!(
        fs::read(worktree.join("policy.ts")).unwrap(),
        fs::read(repo.path().join("policy.ts")).unwrap()
    );
}
