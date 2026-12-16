use margin_core::{
    git,
    model::{CheckoutMode, CreateTaskOptions},
    service::{Action, Service},
};
use std::{fs, path::Path};

fn run(root: &Path, args: &[&str]) {
    git::output(root, args).unwrap();
}

fn options(reference: &str, checkout_mode: CheckoutMode) -> Option<CreateTaskOptions> {
    Some(CreateTaskOptions {
        branch_ref: reference.into(),
        checkout_mode,
        new_branch: None,
    })
}

fn repository(root: &Path) {
    fs::create_dir(root).unwrap();
    run(root, &["init", "-b", "main"]);
    run(root, &["config", "user.name", "Margin"]);
    run(root, &["config", "user.email", "test@example.invalid"]);
    run(root, &["config", "core.autocrlf", "false"]);
    fs::write(root.join("file.txt"), "original\n").unwrap();
    run(root, &["add", "."]);
    run(root, &["commit", "-m", "base"]);
}

#[test]
fn creation_pins_selected_local_or_cached_remote_base_without_copying_dirty_head() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    repository(&repo);
    let base = git::text(&repo, &["rev-parse", "HEAD"]).unwrap();
    run(&repo, &["branch", "older"]);
    run(&repo, &["update-ref", "refs/remotes/origin/main", &base]);
    run(
        &repo,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    run(&repo, &["tag", "older"]);
    fs::write(repo.join("file.txt"), "HEAD is ahead\n").unwrap();
    run(&repo, &["commit", "-am", "ahead"]);
    let head = git::text(&repo, &["rev-parse", "HEAD"]).unwrap();
    fs::write(repo.join("file.txt"), "dirty original checkout\n").unwrap();
    fs::write(repo.join("untracked.txt"), "keep me\n").unwrap();
    let status = git::output(&repo, &["status", "--porcelain=v1", "-z"])
        .unwrap()
        .stdout;
    let service = Service::open(temp.path().join("state"), |_| {}).unwrap();
    let branches = service
        .list_project_branches(repo.to_str().unwrap())
        .unwrap();
    assert_eq!(
        branches
            .iter()
            .find(|b| b.r#ref == "refs/heads/main")
            .unwrap()
            .checkout_path
            .as_deref(),
        fs::canonicalize(&repo).unwrap().to_str()
    );
    assert!(branches
        .iter()
        .find(|b| b.r#ref == "refs/heads/older")
        .unwrap()
        .checkout_path
        .is_none());
    assert!(branches
        .iter()
        .find(|b| b.r#ref == "refs/remotes/origin/main")
        .unwrap()
        .checkout_path
        .is_none());
    assert!(!branches
        .iter()
        .any(|b| b.r#ref.ends_with("/HEAD") || b.r#ref.starts_with("refs/tags/")));
    for reference in ["refs/heads/older", "refs/remotes/origin/main"] {
        let task = service
            .create_task_with_options(
                repo.to_str().unwrap(),
                "Selected base",
                None,
                options(reference, CheckoutMode::New),
                None,
            )
            .unwrap();
        assert_eq!(task.base_commit, base);
        assert!(task.branch.starts_with("margin/task-"));
        let root = service.task_worktree(&task.id).unwrap();
        assert_ne!(root, repo);
        assert_eq!(git::text(&root, &["rev-parse", "HEAD"]).unwrap(), base);
        assert_eq!(
            fs::read_to_string(root.join("file.txt")).unwrap(),
            "original\n"
        );
        assert!(!root.join("untracked.txt").exists());
    }
    let legacy = service
        .create_task(repo.to_str().unwrap(), "Legacy default", None)
        .unwrap();
    assert_eq!(legacy.base_commit, head);
    assert_eq!(
        fs::read_to_string(Path::new(&legacy.worktree_path).join("file.txt")).unwrap(),
        "HEAD is ahead\n"
    );
    for reference in [
        "main",
        "HEAD",
        "--help",
        "refs/tags/older",
        "refs/heads/older~1",
        "refs/heads/missing",
    ] {
        assert!(service
            .create_task_with_options(
                repo.to_str().unwrap(),
                "Invalid",
                None,
                options(reference, CheckoutMode::New),
                None
            )
            .is_err());
    }
    for reference in ["refs/heads/older", "refs/remotes/origin/main"] {
        assert!(service
            .create_task_with_options(
                repo.to_str().unwrap(),
                "Unavailable reuse",
                None,
                options(reference, CheckoutMode::Reuse),
                None
            )
            .is_err());
    }
    assert_eq!(
        git::output(&repo, &["status", "--porcelain=v1", "-z"])
            .unwrap()
            .stdout,
        status
    );
    assert_eq!(
        git::text(&repo, &["symbolic-ref", "HEAD"]).unwrap(),
        "refs/heads/main"
    );
}

#[test]
fn reuse_retains_dirty_main_and_linked_checkouts_and_persists_identity() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    repository(&repo);
    let linked = temp.path().join("linked café with spaces");
    run(
        &repo,
        &["worktree", "add", "-b", "topic", linked.to_str().unwrap()],
    );
    let data = temp.path().join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    let mut tasks = Vec::new();
    for (checkout, reference) in [(&repo, "refs/heads/main"), (&linked, "refs/heads/topic")] {
        fs::write(checkout.join("file.txt"), "staged version\n").unwrap();
        run(checkout, &["add", "file.txt"]);
        fs::write(checkout.join("file.txt"), "unstaged version\n").unwrap();
        fs::write(checkout.join("untracked.txt"), "untracked version\n").unwrap();
        let before = git::fingerprint(checkout).unwrap();
        let index = git::output(checkout, &["show", ":file.txt"])
            .unwrap()
            .stdout;
        let task = service
            .create_task_with_options(
                repo.to_str().unwrap(),
                "Reuse",
                None,
                options(reference, CheckoutMode::Reuse),
                None,
            )
            .unwrap();
        assert_eq!(
            service.task_worktree(&task.id).unwrap(),
            fs::canonicalize(checkout).unwrap()
        );
        assert_eq!(task.branch, reference.strip_prefix("refs/heads/").unwrap());
        assert!(task.messages[0].text.contains("reuses an existing"));
        assert_eq!(git::fingerprint(checkout).unwrap(), before);
        assert_eq!(
            git::output(checkout, &["show", ":file.txt"])
                .unwrap()
                .stdout,
            index
        );
        tasks.push(task);
    }
    assert_eq!(fs::read_dir(data.join("worktrees")).unwrap().count(), 0);
    // An old record without explicit checkout identity must not authorize external paths.
    let mut untrusted = tasks[0].clone();
    untrusted.id = "legacy-external".into();
    untrusted.checkout_identity = None;
    margin_core::store::Store::open(&data.join("margin.sqlite3"))
        .unwrap()
        .save(&untrusted)
        .unwrap();
    assert!(service.task_worktree(&untrusted.id).is_err());
    drop(service);
    let service = Service::open(data, |_| {}).unwrap();
    for task in &tasks {
        assert_eq!(
            service.task(&task.id).unwrap().checkout_identity,
            task.checkout_identity
        );
        assert_eq!(
            service.task_worktree(&task.id).unwrap(),
            Path::new(&task.worktree_path)
        );
    }
    // Switching the checkout to another branch keeps the thread in it, as agents do for
    // a pull request, but removes the old branch's reuse choice.
    run(&linked, &["switch", "-c", "moved"]);
    assert_eq!(
        service.task_worktree(&tasks[1].id).unwrap(),
        Path::new(&tasks[1].worktree_path)
    );
    assert!(service.refresh(&tasks[1].id).is_ok());
    assert!(service.capture_diff(&tasks[1].id).is_ok());
    assert!(service
        .list_project_branches(repo.to_str().unwrap())
        .unwrap()
        .iter()
        .find(|b| b.r#ref == "refs/heads/topic")
        .unwrap()
        .checkout_path
        .is_none());
    assert!(service
        .create_task_with_options(
            repo.to_str().unwrap(),
            "Stale",
            None,
            options("refs/heads/topic", CheckoutMode::Reuse),
            None
        )
        .is_err());
    // Even a valid replacement repository with the same branch name is not the saved checkout.
    let moved = temp.path().join("old-linked");
    fs::rename(&linked, &moved).unwrap();
    repository(&linked);
    run(&linked, &["switch", "-c", "topic"]);
    assert!(service.task_worktree(&tasks[1].id).is_err());
    assert!(service
        .start(&tasks[1].id, Action::Code("Must not run".into(), vec![]))
        .is_err());
}

#[test]
fn branch_choices_prefer_latest_valid_saved_checkout_then_registered_worktree() {
    use margin_core::store::Store;
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    repository(&repo);
    let data = temp.path().join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    let first = service
        .create_task_with_options(
            repo.to_str().unwrap(),
            "First",
            None,
            options("refs/heads/main", CheckoutMode::Reuse),
            None,
        )
        .unwrap();
    let linked = temp.path().join("also-main");
    run(
        &repo,
        &[
            "worktree",
            "add",
            "--force",
            linked.to_str().unwrap(),
            "main",
        ],
    );
    let mut latest = first.clone();
    latest.id = "latest".into();
    latest.created_at = "2099-01-01T00:00:00Z".into();
    latest.worktree_path = linked.to_string_lossy().into();
    latest.checkout_identity = Some(git::checkout_identity(&linked).unwrap());
    Store::open(&data.join("margin.sqlite3"))
        .unwrap()
        .save(&latest)
        .unwrap();
    let choice = || {
        service
            .list_project_branches(repo.to_str().unwrap())
            .unwrap()
            .into_iter()
            .find(|b| b.r#ref == "refs/heads/main")
            .unwrap()
            .checkout_path
            .unwrap()
    };
    assert_eq!(Path::new(&choice()), fs::canonicalize(&linked).unwrap());
    let reused = service
        .create_task_with_options(
            repo.to_str().unwrap(),
            "Latest",
            None,
            options("refs/heads/main", CheckoutMode::Reuse),
            None,
        )
        .unwrap();
    assert_eq!(
        Path::new(&reused.worktree_path),
        fs::canonicalize(&linked).unwrap()
    );
    run(&linked, &["switch", "-c", "other"]);
    assert_eq!(Path::new(&choice()), fs::canonicalize(&repo).unwrap());
}

#[test]
fn branch_comparisons_use_real_cached_refs_and_current_dirty_worktree_without_saving() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    repository(&repo);
    let original = git::text(&repo, &["rev-parse", "HEAD"]).unwrap();
    run(
        &repo,
        &["update-ref", "refs/remotes/origin/main", &original],
    );
    run(
        &repo,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    run(&repo, &["branch", "origin/main"]); // Deliberately ambiguous short name.
    run(&repo, &["tag", "main"]);
    fs::write(repo.join("file.txt"), "committed task change\n").unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-m", "local ahead"]);
    let ahead = git::text(&repo, &["rev-parse", "HEAD"]).unwrap();
    let service = Service::open(temp.path().join("data"), |_| {}).unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Compare branches", None)
        .unwrap();
    let root = Path::new(&task.worktree_path);
    fs::write(root.join("staged.txt"), "staged\n").unwrap();
    run(root, &["add", "staged.txt"]);
    fs::write(root.join("file.txt"), "dirty café  \r\n").unwrap();
    fs::write(root.join("untracked.txt"), "new file\n").unwrap();
    let status_before = git::output(root, &["status", "--porcelain=v1", "-z"])
        .unwrap()
        .stdout;
    let branches = service.list_branches(&task.id).unwrap();
    assert!(branches
        .iter()
        .any(|b| b.r#ref == "refs/heads/main" && b.name == "main"));
    assert!(branches
        .iter()
        .any(|b| b.r#ref == "refs/remotes/origin/main" && b.name == "origin/main"));
    assert!(!branches
        .iter()
        .any(|b| b.r#ref.ends_with("/HEAD") || b.r#ref.starts_with("refs/tags/")));
    let remote = service
        .compare_branch(&task.id, "refs/remotes/origin/main")
        .unwrap();
    assert_eq!(remote.base_commit, original);
    assert!(remote.diff.contains("-original\n"));
    assert!(remote.diff.contains("+dirty café  \r\n"));
    assert!(remote.files.iter().any(|f| f.path == "staged.txt"));
    assert!(remote
        .files
        .iter()
        .any(|f| f.path == "untracked.txt" && f.untracked));
    let local = service.compare_branch(&task.id, "refs/heads/main").unwrap();
    assert_eq!(local.base_commit, ahead);
    assert!(local.diff.contains("-committed task change\n"));
    assert!(service.task(&task.id).unwrap().snapshots.is_empty());
    assert_eq!(
        git::output(root, &["status", "--porcelain=v1", "-z"])
            .unwrap()
            .stdout,
        status_before
    );
    assert_eq!(
        git::text(root, &["symbolic-ref", "HEAD"]).unwrap(),
        format!("refs/heads/{}", task.branch)
    );
    for invalid in [
        "main",
        "origin/main",
        "HEAD",
        "--help",
        "refs/tags/main",
        "refs/remotes/origin/main~1",
        "refs/heads/missing",
    ] {
        assert!(
            service.compare_branch(&task.id, invalid).is_err(),
            "accepted {invalid}"
        );
    }
    run(root, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert!(service
        .compare_branch(&task.id, "refs/remotes/origin/main")
        .is_err());
    assert!(service.list_branches("unknown").is_err());
    assert!(service.task_worktree("../../outside").is_err());
    fs::remove_file(root.join(".git")).unwrap();
    assert!(service.task_worktree(&task.id).is_err());
}
