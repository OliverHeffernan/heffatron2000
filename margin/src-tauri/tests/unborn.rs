//! Chats in a repository with no commits yet, as right after `git init`.
use margin_core::{git, service::Service, thread_info};
use std::{fs, path::Path};

fn run(root: &Path, args: &[&str]) {
    git::output(root, args).unwrap();
}

/// A repository on an unborn `main`, with one staged and one untracked file.
fn unborn_repository(root: &Path) {
    fs::create_dir(root).unwrap();
    run(root, &["init", "-b", "main"]);
    run(root, &["config", "user.name", "Margin"]);
    run(root, &["config", "user.email", "test@example.invalid"]);
    run(root, &["config", "core.autocrlf", "false"]);
    fs::write(root.join("staged.txt"), "staged\n").unwrap();
    run(root, &["add", "staged.txt"]);
    fs::write(root.join("untracked.txt"), "untracked\n").unwrap();
}

#[test]
fn a_chat_starts_in_the_current_checkout_and_saves_diffs_against_the_empty_tree() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    unborn_repository(&repo);
    let service = Service::open(temp.path().join("state"), |_| {}).unwrap();

    let task = service
        .create_in_folder(&repo, "Chat in repo", None, None, None, false, None)
        .unwrap();
    assert_eq!(task.branch, "main");
    assert_eq!(
        Path::new(&task.worktree_path),
        fs::canonicalize(&repo).unwrap()
    );
    let empty = git::empty_tree(&repo).unwrap();
    assert_eq!(task.base_commit, empty);
    // Nothing was committed or switched in the user's repository.
    assert!(git::unborn_branch(&repo).is_some());

    // The saved diff, which `ht2 diff` prints, shows staged and untracked files as added.
    service.capture_diff(&task.id).unwrap();
    let snapshot = service.task(&task.id).unwrap().snapshots.pop().unwrap();
    assert!(
        snapshot.diff.contains("+++ b/staged.txt"),
        "{}",
        snapshot.diff
    );
    assert!(
        snapshot.diff.contains("+++ b/untracked.txt"),
        "{}",
        snapshot.diff
    );
    assert!(service.refresh(&task.id).is_ok());

    // Branch comparisons list the unborn branch and compare it with the empty tree.
    let branches = service.list_branches(&task.id).unwrap();
    assert!(branches.iter().any(|b| b.r#ref == "refs/heads/main"));
    let compared = service.compare_branch(&task.id, "refs/heads/main").unwrap();
    assert_eq!(compared.base_commit, empty);
    assert_eq!(compared.files.len(), 2);

    // The app's new-thread popup offers the unborn branch in its checkout.
    let project = service
        .list_project_branches(repo.to_str().unwrap())
        .unwrap();
    assert_eq!(
        project
            .iter()
            .find(|b| b.r#ref == "refs/heads/main")
            .unwrap()
            .checkout_path
            .as_deref(),
        fs::canonicalize(&repo).unwrap().to_str()
    );

    let info = thread_info::git_info(&repo);
    assert_eq!(info.branch.as_deref(), Some("main"));
    assert_eq!(info.files_changed, 1);
    assert_eq!(info.untracked, 1);
}

#[test]
fn the_chat_keeps_working_after_the_first_commit() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    unborn_repository(&repo);
    let service = Service::open(temp.path().join("state"), |_| {}).unwrap();
    let task = service
        .create_in_folder(&repo, "Chat in repo", None, None, None, false, None)
        .unwrap();
    service.capture_diff(&task.id).unwrap();

    run(&repo, &["commit", "-m", "first"]);
    fs::write(repo.join("staged.txt"), "changed\n").unwrap();

    assert!(service.task_worktree(&task.id).is_ok());
    let refreshed = service.refresh(&task.id).unwrap();
    assert!(refreshed.snapshots.iter().all(|s| s.stale));
    service.capture_diff(&task.id).unwrap();
    let snapshot = service.task(&task.id).unwrap().snapshots.pop().unwrap();
    // Still the thread's whole change since it started, from the empty tree.
    assert!(snapshot.diff.contains("+changed"), "{}", snapshot.diff);
    assert!(
        snapshot.diff.contains("+++ b/untracked.txt"),
        "{}",
        snapshot.diff
    );
    assert!(service.compare_branch(&task.id, "refs/heads/main").is_ok());

    // A second chat in the same checkout now bases itself on the new commit.
    let head = git::text(&repo, &["rev-parse", "HEAD"]).unwrap();
    let second = service
        .create_in_folder(&repo, "Second chat", None, None, None, false, None)
        .unwrap();
    assert_eq!(second.base_commit, head);
}

#[test]
fn worktree_and_branch_options_ask_for_a_first_commit() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    unborn_repository(&repo);
    let service = Service::open(temp.path().join("state"), |_| {}).unwrap();

    let new_worktree = service
        .create_in_folder(&repo, "Chat", None, None, None, true, None)
        .unwrap_err();
    assert_eq!(new_worktree, git::NO_COMMITS);
    let same_branch = service
        .create_in_folder(&repo, "Chat", None, None, Some("main".into()), false, None)
        .unwrap_err();
    assert_eq!(same_branch, git::NO_COMMITS);
    let other_branch = service
        .create_in_folder(
            &repo,
            "Chat",
            None,
            None,
            Some("feature".into()),
            false,
            None,
        )
        .unwrap_err();
    assert_eq!(other_branch, git::NO_COMMITS);

    // No commit, branch or worktree was created.
    assert!(git::unborn_branch(&repo).is_some());
    assert!(git::text(&repo, &["for-each-ref"]).unwrap().is_empty());
    assert_eq!(git::checkouts(&repo).unwrap().len(), 1);
    assert!(service
        .state()
        .unwrap()
        .tasks
        .iter()
        .all(|t| t.title != "Chat"));
}
