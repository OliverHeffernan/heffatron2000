#![cfg(unix)]
use margin_core::{
    cli::ipc::{call, Request, Server, UiRequest},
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
async fn ht2_turns_terminals_into_chats_in_their_folder() {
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
    let window: Arc<Mutex<Vec<UiRequest>>> = Arc::default();
    let server = Server::bind(&data).await.unwrap();
    let seen = window.clone();
    tokio::spawn(server.run(service.clone(), move |request| {
        seen.lock().unwrap().push(request)
    }));
    let ask = |request: Request| {
        let data = data.clone();
        tokio::task::spawn_blocking(move || call(&data, &request))
    };

    // A prompt from a subfolder of an app terminal starts a chat in the current
    // checkout, and asks the window to put it in that terminal's tab.
    let start = Request::Chat {
        folder: repo.join("src").to_string_lossy().into(),
        prompt: "Fix the flaky login test\nIt fails one run in five.".into(),
        model: None,
        agent: None,
        branch: None,
        new_worktree: false,
        terminal: Some("terminal-1".into()),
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
    let canonical_repo = fs::canonicalize(&repo)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(task.repo_path, canonical_repo);
    assert_eq!(task.worktree_path, task.repo_path);
    assert_eq!(
        task.messages
            .iter()
            .find(|m| m.role == "user")
            .unwrap()
            .text,
        "Fix the flaky login test\nIt fails one run in five."
    );
    assert_eq!(
        window.lock().unwrap().drain(..).collect::<Vec<_>>(),
        vec![UiRequest::ShowChat {
            task_id: id.clone(),
            folder: canonical_repo.clone(),
            terminal: Some("terminal-1".into()),
        }]
    );

    // An unknown branch is refused before anything is created.
    let error = ask(Request::Chat {
        folder: repo.to_string_lossy().into(),
        prompt: "Another".into(),
        model: None,
        agent: None,
        branch: Some("does-not-exist".into()),
        new_worktree: false,
        terminal: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
    assert!(error.contains("does-not-exist"), "{error}");
    assert_eq!(service.state().unwrap().tasks.len(), 1);
    assert!(window.lock().unwrap().is_empty());

    // Outside Git, a chat without a prompt works directly in the folder, waiting for
    // its first message, and opens in that folder's workspace.
    let plain = root.join("notes");
    fs::create_dir_all(&plain).unwrap();
    let reply = ask(Request::Chat {
        folder: plain.to_string_lossy().into(),
        prompt: String::new(),
        model: None,
        agent: None,
        branch: None,
        new_worktree: false,
        terminal: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    let canonical_plain = fs::canonicalize(&plain).unwrap();
    assert_eq!(reply["title"], "Chat in notes");
    let notes = service.task(reply["id"].as_str().unwrap()).unwrap();
    assert_eq!(notes.repo_path, "");
    assert_eq!(notes.worktree_path, canonical_plain.to_string_lossy());
    assert!(!notes.messages.iter().any(|m| m.role == "user"));
    assert_eq!(service.task_worktree(&notes.id).unwrap(), canonical_plain);
    // Archiving a plain-folder chat leaves the folder alone.
    service.set_task_archived(&notes.id, true).unwrap();
    assert!(canonical_plain.is_dir());

    // Resuming shows an existing thread; archived threads must be restored first.
    let error = ask(Request::Resume {
        task_id: notes.id.clone(),
        folder: plain.to_string_lossy().into(),
        terminal: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
    assert!(error.contains("archived"), "{error}");
    window.lock().unwrap().clear();
    ask(Request::Resume {
        task_id: id.clone(),
        folder: repo.join("src").to_string_lossy().into(),
        terminal: Some("terminal-2".into()),
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    assert_eq!(
        *window.lock().unwrap(),
        vec![UiRequest::ShowChat {
            task_id: id.clone(),
            folder: canonical_repo,
            terminal: Some("terminal-2".into()),
        }]
    );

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
