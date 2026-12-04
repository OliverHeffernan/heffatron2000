use margin_core::{
    terminal::plain_path,
    worktrees::{linked_worktree, remove_clean},
};
use std::{fs, path::Path, process::Command};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[test]
fn closing_a_workspace_removes_only_clean_linked_worktrees_nothing_else_uses() {
    let root = tempfile::tempdir().unwrap();
    // Resolved, but in the plain form Git takes on Windows.
    let root = plain_path(&fs::canonicalize(root.path()).unwrap());
    let repo = root.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::write(repo.join(".gitignore"), "build/\n").unwrap();
    fs::create_dir(repo.join("src")).unwrap();
    fs::write(repo.join("src/a.txt"), "a").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    let add = |name: &str| {
        let path = root.join(name);
        git(
            &repo,
            &["worktree", "add", "-q", "-b", name, &path.to_string_lossy()],
        );
        path
    };

    // The main checkout is never a linked worktree, so it is never removed.
    assert!(linked_worktree(&repo).is_none());
    assert!(linked_worktree(&root).is_none());
    assert!(remove_clean(std::slice::from_ref(&repo), &[]).is_empty());
    assert!(repo.join("src/a.txt").exists());

    // Uncommitted and untracked work keeps a worktree.
    let edited = add("edited");
    fs::write(edited.join("src/a.txt"), "changed").unwrap();
    let untracked = add("untracked");
    fs::write(untracked.join("new.txt"), "new").unwrap();
    assert!(remove_clean(&[edited.clone(), untracked.clone()], &[]).is_empty());
    assert!(edited.exists() && untracked.exists());

    // So does another workspace or a running thread in it.
    let used = add("used");
    assert!(remove_clean(std::slice::from_ref(&used), &[used.join("src")]).is_empty());
    assert!(used.exists());

    // A clean worktree goes, found from a folder inside it; ignored files do not count
    // as changes, and its branch stays.
    let clean = add("clean");
    fs::create_dir(clean.join("build")).unwrap();
    fs::write(clean.join("build/out"), "x").unwrap();
    assert_eq!(linked_worktree(&clean.join("src")).unwrap().0, clean);
    assert_eq!(
        remove_clean(&[clean.join("src"), clean.clone()], &[]),
        vec![clean.clone()]
    );
    assert!(!clean.exists());
    git(&repo, &["rev-parse", "--verify", "refs/heads/clean"]);
}
