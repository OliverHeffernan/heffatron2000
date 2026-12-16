use margin_core::{git, service::Service, sidebar};
use serde_json::json;
use std::{fs, path::Path};

fn repository(root: &Path) {
    fs::create_dir_all(root).unwrap();
    for args in [
        &["init", "-b", "main"][..],
        &["config", "user.name", "Margin test"],
        &["config", "user.email", "test@example.invalid"],
    ] {
        git::output(root, args).unwrap();
    }
    fs::write(root.join("a.txt"), "one\n").unwrap();
    git::output(root, &["add", "."]).unwrap();
    git::output(root, &["commit", "-m", "Fixture"]).unwrap();
}

#[test]
fn project_icons_are_shared_by_project_replaced_and_reset() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let png = files.path().join("Icon.PNG");
    fs::write(&png, b"\x89PNG fixture").unwrap();
    let svg = files.path().join("icon.svg");
    fs::write(&svg, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    let text = files.path().join("icon.txt");
    fs::write(&text, "not an image").unwrap();

    assert!(sidebar::project_icons(data.path()).is_empty());
    assert!(sidebar::set_project_icon(data.path(), "/repo", &text).is_err());
    assert!(sidebar::set_project_icon(data.path(), "", &png).is_err());
    sidebar::set_project_icon(data.path(), "/repo", &png).unwrap();
    sidebar::set_project_icon(data.path(), "/other", &svg).unwrap();
    let icons = sidebar::project_icons(data.path());
    let repo = sidebar::project_id("/repo");
    assert_eq!(icons.len(), 2);
    assert!(icons[&repo].starts_with("data:image/png;base64,"));
    assert!(icons[&sidebar::project_id("/other")].starts_with("data:image/svg+xml;base64,"));

    // A new icon replaces the old one, even with another format.
    sidebar::set_project_icon(data.path(), "/repo", &svg).unwrap();
    let icons = sidebar::project_icons(data.path());
    assert_eq!(icons.len(), 2);
    assert!(icons[&repo].starts_with("data:image/svg+xml"));

    sidebar::reset_project_icon(data.path(), "/repo").unwrap();
    let icons = sidebar::project_icons(data.path());
    assert!(!icons.contains_key(&repo));
    assert_eq!(icons.len(), 1);
}

#[test]
fn renaming_keeps_the_branch_and_status_changes_are_timed() {
    let fixture = tempfile::tempdir().unwrap();
    let repo = fixture.path().join("project");
    repository(&repo);
    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    let task = service
        .create_task(repo.to_str().unwrap(), "Original", None)
        .unwrap();
    assert!(task.status_since.is_some());
    let renamed = service.rename_task(&task.id, "  Better name ").unwrap();
    assert_eq!(renamed.title, "Better name");
    assert_eq!(renamed.branch, task.branch);
    assert_eq!(renamed.status_since, task.status_since);
    assert!(service.rename_task(&task.id, "   ").is_err());
    assert!(service.rename_task(&task.id, &"x".repeat(201)).is_err());
    assert_eq!(service.task(&task.id).unwrap().title, "Better name");
}

#[test]
fn thread_details_count_changes_and_commits_against_the_upstream() {
    let fixture = tempfile::tempdir().unwrap();
    let origin = fixture.path().join("origin");
    repository(&origin);
    let repo = fixture.path().join("project");
    git::output(
        fixture.path(),
        &["clone", origin.to_str().unwrap(), repo.to_str().unwrap()],
    )
    .unwrap();
    for args in [
        &["config", "user.name", "Margin test"][..],
        &["config", "user.email", "test@example.invalid"],
    ] {
        git::output(&repo, args).unwrap();
    }
    fs::write(repo.join("b.txt"), "two\n").unwrap();
    git::output(&repo, &["add", "."]).unwrap();
    git::output(&repo, &["commit", "-m", "Local"]).unwrap();
    fs::write(origin.join("c.txt"), "three\n").unwrap();
    git::output(&origin, &["add", "."]).unwrap();
    git::output(&origin, &["commit", "-m", "Remote"]).unwrap();
    git::output(&repo, &["fetch"]).unwrap();
    fs::write(repo.join("a.txt"), "changed\n").unwrap();
    fs::write(repo.join("b.txt"), "staged\n").unwrap();
    git::output(&repo, &["add", "b.txt"]).unwrap();
    fs::write(repo.join("new.txt"), "untracked\n").unwrap();

    let service = Service::open(fixture.path().join("state"), |_| {}).unwrap();
    let task = service
        .create_task_with_options(
            repo.to_str().unwrap(),
            "Details",
            None,
            Some(margin_core::model::CreateTaskOptions {
                branch_ref: "refs/heads/main".into(),
                checkout_mode: margin_core::model::CheckoutMode::Reuse,
                new_branch: None,
            }),
            None,
        )
        .unwrap();
    let details = sidebar::thread_details(&task);
    assert_eq!(details.error, None);
    assert_eq!(
        (details.staged, details.unstaged, details.untracked),
        (1, 1, 1)
    );
    assert_eq!((details.ahead, details.behind), (Some(1), Some(1)));
    assert_eq!(details.upstream.as_deref(), Some("origin/main"));
}

#[test]
fn pull_request_checks_summarise_to_the_worst_outcome() {
    let summary = |rollup: serde_json::Value| sidebar::check_summary(&rollup);
    assert_eq!(summary(json!([])), None);
    assert_eq!(summary(json!(null)), None);
    assert_eq!(
        summary(json!([{"status": "COMPLETED", "conclusion": "SUCCESS"}, {"state": "SUCCESS"}]))
            .as_deref(),
        Some("passing")
    );
    assert_eq!(
        summary(json!([{"status": "COMPLETED", "conclusion": "SUCCESS"}, {"status": "IN_PROGRESS", "conclusion": ""}])).as_deref(),
        Some("pending")
    );
    assert_eq!(
        summary(json!([{"state": "PENDING"}, {"status": "COMPLETED", "conclusion": "FAILURE"}]))
            .as_deref(),
        Some("failing")
    );
    assert_eq!(
        summary(json!([{"status": "COMPLETED", "conclusion": "SKIPPED"}])).as_deref(),
        Some("passing")
    );
}

#[test]
fn the_terminal_is_the_app_chosen_for_shell_scripts() {
    let handlers =
        |list: serde_json::Value| sidebar::terminal_handler(&json!({"LSHandlers": list}));
    assert_eq!(handlers(json!([])), None);
    assert_eq!(
        handlers(json!([
            {"LSHandlerContentType": "public.html", "LSHandlerRoleAll": "com.apple.safari"},
            {"LSHandlerContentType": "public.unix-executable", "LSHandlerRoleShell": "com.googlecode.iterm2"},
        ]))
        .as_deref(),
        Some("com.googlecode.iterm2")
    );
    assert_eq!(
        handlers(json!([
            {"LSHandlerContentType": "public.unix-executable", "LSHandlerRoleAll": "com.googlecode.iterm2"},
            {"LSHandlerContentType": "com.apple.terminal.shell-script", "LSHandlerRoleAll": "com.mitchellh.ghostty"},
        ]))
        .as_deref(),
        Some("com.mitchellh.ghostty")
    );
}
