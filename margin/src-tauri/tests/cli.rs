#![cfg(unix)]
use margin_core::{
    cli::ipc::{call, Request, Server},
    git,
    model::Settings,
    service::Service,
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
    time::Duration,
};

#[tokio::test(flavor = "multi_thread")]
async fn ht2_starts_tasks_without_the_window_and_forwards_popup_requests() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let peer = root.join("codex.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let repo = root.join("project");
    fs::create_dir_all(repo.join("src")).unwrap();
    for args in [
        &["init"][..],
        &["config", "user.name", "Margin test"],
        &["config", "user.email", "test@example.invalid"],
    ] {
        git::output(&repo, args).unwrap();
    }
    fs::write(repo.join("src/policy.ts"), "export const retries = 2;\n").unwrap();
    git::output(&repo, &["add", "."]).unwrap();
    git::output(&repo, &["commit", "-m", "Fixture"]).unwrap();

    let data = root.join("state");
    let service = Service::open(data.clone(), |_| {}).unwrap();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), peer.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    let window: Arc<Mutex<Vec<Request>>> = Arc::default();
    let server = Server::bind(&data).await.unwrap();
    let seen = window.clone();
    tokio::spawn(server.run(service.clone(), move |request| {
        seen.lock().unwrap().push(request)
    }));
    let ask = |request: Request| {
        let data = data.clone();
        tokio::task::spawn_blocking(move || call(&data, &request))
    };

    // A prompt from a subfolder starts a task in the current checkout, as ht2 sends
    // by default, without showing the window.
    let current = git::text(&repo, &["symbolic-ref", "-q", "HEAD"]).unwrap();
    let start = Request::Start {
        project: repo.join("src").to_string_lossy().into(),
        prompt: "Fix the flaky login test\nIt fails one run in five.".into(),
        model: None,
        agent: None,
        branch: Some(current),
        reuse: true,
    };
    let reply = ask(start).await.unwrap().unwrap().unwrap();
    let id = reply["id"].as_str().unwrap().to_owned();
    assert_eq!(reply["title"], "Fix the flaky login test");
    let task = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let task = service.task(&id).unwrap();
            if task.messages.iter().any(|m| m.role == "user") {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        task.repo_path,
        fs::canonicalize(&repo).unwrap().to_string_lossy()
    );
    assert_eq!(task.worktree_path, task.repo_path);
    assert_eq!(
        task.messages
            .iter()
            .find(|m| m.role == "user")
            .unwrap()
            .text,
        "Fix the flaky login test\nIt fails one run in five."
    );
    assert!(window.lock().unwrap().is_empty());

    // An unknown branch is refused before anything is created.
    let error = ask(Request::Start {
        project: repo.to_string_lossy().into(),
        prompt: "Another".into(),
        model: None,
        agent: None,
        branch: Some("does-not-exist".into()),
        reuse: false,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
    assert!(error.contains("does-not-exist"), "{error}");
    assert_eq!(service.state().unwrap().tasks.len(), 1);

    // Files outside the thread's worktree are refused; the popup request reaches the window.
    let error = ask(Request::Open {
        task_id: id.clone(),
        // The fixture beside the project exists, but is outside the checkout.
        file: Some("../codex.py".into()),
        line: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
    assert!(error.contains("inside this task worktree"), "{error}");
    let popup = Request::NewPrompt {
        project: Some(repo.to_string_lossy().into()),
        prompt: String::new(),
        branch: None,
    };
    ask(popup.clone()).await.unwrap().unwrap().unwrap();
    assert_eq!(*window.lock().unwrap(), vec![popup]);

    // A request with someone else's token is refused.
    let endpoint = data.join("cli.json");
    assert_eq!(
        fs::metadata(&endpoint).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let mut forged: serde_json::Value =
        serde_json::from_slice(&fs::read(&endpoint).unwrap()).unwrap();
    forged["token"] = "guess".into();
    fs::write(&endpoint, forged.to_string()).unwrap();
    let error = ask(Request::Archive {
        task_id: id.clone(),
        archived: true,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
    assert!(error.contains("not authorised"), "{error}");
    assert!(!service.task(&id).unwrap().archived);
}
