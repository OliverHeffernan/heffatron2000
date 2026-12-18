#![cfg(unix)]
use margin_core::{
    cli::{
        browser_command,
        ipc::{call, BrowserRequest, Request, Server, UiRequest},
        BrowserCommand,
    },
    git,
    model::Settings,
    service::Service,
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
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
        background: false,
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
            background: false,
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
        background: false,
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
        background: false,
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
            folder: canonical_repo.clone(),
            terminal: Some("terminal-2".into()),
            background: false,
        }]
    );

    // ht2 browse shows a page in place of the terminal it ran in.
    window.lock().unwrap().clear();
    let reply = ask(Request::Browse {
        address: "localhost:5173/app".into(),
        folder: repo.join("src").to_string_lossy().into(),
        terminal: Some("terminal-3".into()),
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    assert_eq!(reply["url"], "http://localhost:5173/app");
    assert_eq!(
        *window.lock().unwrap(),
        vec![UiRequest::ShowBrowser {
            url: "http://localhost:5173/app".into(),
            folder: canonical_repo.clone(),
            terminal: Some("terminal-3".into()),
            tab: None,
        }]
    );
    let error = ask(Request::Browse {
        address: "file:///etc/passwd".into(),
        folder: repo.to_string_lossy().into(),
        terminal: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
    assert!(error.contains("http and https"), "{error}");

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

#[test]
fn browse_addresses() {
    use margin_core::cli::ipc::page_address;
    let dir = tempfile::tempdir().unwrap();
    let here = dir.path();
    assert_eq!(page_address("", here).unwrap(), "https://duckduckgo.com/");
    assert_eq!(
        page_address("https://example.com/a?b=c", here).unwrap(),
        "https://example.com/a?b=c"
    );
    assert_eq!(
        page_address("github.com/rust-lang", here).unwrap(),
        "https://github.com/rust-lang"
    );
    assert_eq!(
        page_address("localhost:3000", here).unwrap(),
        "http://localhost:3000"
    );
    assert_eq!(
        page_address("127.0.0.1:8080/x", here).unwrap(),
        "http://127.0.0.1:8080/x"
    );
    assert_eq!(
        page_address("rust borrow checker", here).unwrap(),
        "https://duckduckgo.com/?q=rust+borrow+checker"
    );
    assert_eq!(
        page_address("c++ & you", here).unwrap(),
        "https://duckduckgo.com/?q=c%2B%2B+%26+you"
    );
    for refused in [
        "javascript:alert(1)",
        "ftp://example.com",
        "data:text/html,x",
    ] {
        assert!(page_address(refused, here).is_err(), "{refused}");
    }

    // Local files open as file:// addresses: by URL, or by path, relative ones from the
    // folder ht2 ran in. A name like a domain is a file only when the file exists.
    fs::create_dir_all(here.join("my site")).unwrap();
    fs::write(here.join("my site/index.html"), "<h1>hi</h1>").unwrap();
    fs::write(here.join("page.html"), "<h1>hi</h1>").unwrap();
    let real = fs::canonicalize(here).unwrap();
    let url = |name: &str| {
        format!(
            "file://{}/{name}",
            margin_core::terminal::plain_path(&real)
                .to_string_lossy()
                .replace('\\', "/")
        )
        .replace("file://C:", "file:///C:")
    };
    let site = url("my%20site/index.html");
    assert_eq!(page_address("./my site/index.html", here).unwrap(), site);
    assert_eq!(
        page_address(&real.join("my site/index.html").to_string_lossy(), here).unwrap(),
        site
    );
    assert_eq!(
        page_address(&format!("{site}#intro"), here).unwrap(),
        format!("{site}#intro")
    );
    assert_eq!(page_address("page.html", here).unwrap(), url("page.html"));
    assert_eq!(
        page_address("other.html", here).unwrap(),
        "https://other.html"
    );
    assert!(page_address("./missing.html", here)
        .unwrap_err()
        .contains("no file"));
    assert!(page_address("./my site", here)
        .unwrap_err()
        .contains("folder"));
}

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(String::from).collect()
}

#[test]
fn ht2_browser_commands_parse_into_requests() {
    let cwd = Path::new("/work/project");
    let parse = |line: &str| browser_command(&words(line), cwd);
    let request = |line: &str| parse(line).unwrap().request;
    assert_eq!(
        parse("ls --json").unwrap(),
        BrowserCommand {
            request: BrowserRequest::List,
            json: true,
            output: None,
        }
    );
    assert_eq!(
        request("open localhost:5173"),
        BrowserRequest::Open {
            address: "localhost:5173".into(),
            folder: "/work/project".into(),
            tab: None,
        }
    );
    assert_eq!(
        request("go -t ab12 rust borrow checker"),
        BrowserRequest::Navigate {
            tab: Some("ab12".into()),
            address: "rust borrow checker".into(),
        }
    );
    assert_eq!(request("read"), BrowserRequest::Read { tab: None });
    assert_eq!(
        request("click --tab=ab12 7"),
        BrowserRequest::Click {
            tab: Some("ab12".into()),
            target: "7".into(),
        }
    );
    assert_eq!(
        request("type #q hello world --submit"),
        BrowserRequest::Type {
            tab: None,
            target: "#q".into(),
            text: "hello world".into(),
            submit: true,
        }
    );
    // Words after -- are the script's, even ones that look like options.
    assert_eq!(
        request("eval -- document.title --x"),
        BrowserRequest::Eval {
            tab: None,
            script: "document.title --x".into(),
        }
    );
    assert_eq!(
        parse("screenshot shots/page.png").unwrap(),
        BrowserCommand {
            request: BrowserRequest::Screenshot { tab: None },
            json: false,
            output: Some("/work/project/shots/page.png".into()),
        }
    );
    for refused in [
        "",
        "fly",
        "navigate",
        "click",
        "click 1 2",
        "type 3",
        "eval",
        "read extra",
        "list --tab x",
        "screenshot a.png b.png",
    ] {
        let args: Vec<String> = if refused.is_empty() {
            vec![]
        } else {
            words(refused)
        };
        assert!(browser_command(&args, cwd).is_err(), "{refused}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ht2_browser_requests_reach_the_browser_handler() {
    let fixture = tempfile::tempdir().unwrap();
    let data = fixture.path().join("state");
    let plain = fixture.path().join("notes");
    fs::create_dir_all(&plain).unwrap();
    let service = Service::open(data.clone(), |_| {}).unwrap();
    let ask = |request: Request| {
        let data = data.clone();
        tokio::task::spawn_blocking(move || call(&data, &request))
    };

    // Without a handler, as outside the desktop app, browser requests are refused.
    let server = Server::bind(&data).await.unwrap();
    let task = tokio::spawn(server.run(service.clone(), |_| {}));
    let error = ask(Request::Browser(BrowserRequest::List))
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(error.contains("desktop app"), "{error}");
    task.abort();

    let window: Arc<Mutex<Vec<UiRequest>>> = Arc::default();
    let handled: Arc<Mutex<Vec<BrowserRequest>>> = Arc::default();
    let seen = handled.clone();
    let server = Server::bind(&data).await.unwrap().browser(move |request| {
        seen.lock().unwrap().push(request.clone());
        async move { Ok(serde_json::json!({ "handled": format!("{request:?}") })) }
    });
    let shown = window.clone();
    tokio::spawn(server.run(service.clone(), move |request| {
        shown.lock().unwrap().push(request)
    }));

    // Open names the new tab, asks the window for it in the folder's workspace, and hands
    // the handler the page's address and that tab.
    ask(Request::Browser(BrowserRequest::Open {
        address: "example.com/docs".into(),
        folder: plain.to_string_lossy().into(),
        tab: None,
    }))
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    let canonical_plain = fs::canonicalize(&plain)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let opened = handled.lock().unwrap().remove(0);
    let BrowserRequest::Open {
        address,
        folder,
        tab: Some(tab),
    } = opened
    else {
        panic!("{opened:?}");
    };
    assert_eq!(address, "https://example.com/docs");
    assert_eq!(folder, canonical_plain);
    assert!(tab.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    assert_eq!(
        *window.lock().unwrap(),
        vec![UiRequest::ShowBrowser {
            url: "https://example.com/docs".into(),
            folder: canonical_plain,
            terminal: None,
            tab: Some(tab),
        }]
    );

    // Navigate takes what was typed, like the address bar; other schemes never reach a page.
    ask(Request::Browser(BrowserRequest::Navigate {
        tab: Some("ab".into()),
        address: "localhost:3000".into(),
    }))
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    for address in ["javascript:alert(1)", "file:///etc/passwd"] {
        let error = ask(Request::Browser(BrowserRequest::Navigate {
            tab: None,
            address: address.into(),
        }))
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
        assert!(error.contains("http and https"), "{error}");
    }
    let reply = ask(Request::Browser(BrowserRequest::Eval {
        tab: None,
        script: "document.title".into(),
    }))
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    assert!(reply["handled"].as_str().unwrap().contains("Eval"));
    assert_eq!(
        *handled.lock().unwrap(),
        vec![
            BrowserRequest::Navigate {
                tab: Some("ab".into()),
                address: "http://localhost:3000".into(),
            },
            BrowserRequest::Eval {
                tab: None,
                script: "document.title".into(),
            },
        ]
    );
    assert_eq!(window.lock().unwrap().len(), 1);

    // The request on the wire: one line, with the browser action beside the command.
    assert_eq!(
        serde_json::to_value(Request::Browser(BrowserRequest::Click {
            tab: None,
            target: "3".into(),
        }))
        .unwrap(),
        serde_json::json!({ "command": "browser", "action": "click", "tab": null, "target": "3" })
    );
}

#[test]
fn ht2_layout_commands_parse_into_app_actions() {
    use margin_core::{
        app_actions::{AppAction, Chat, Edge, NewChat, Open},
        cli::actions_command,
    };
    let cwd = Path::new("/work/project");
    let parse = |command: &str, line: &str| actions_command(command, &words(line), cwd);
    let one = |command: &str, line: &str| {
        let parsed = parse(command, line).unwrap();
        assert_eq!(parsed.actions.len(), 1);
        parsed.actions.into_iter().next().unwrap()
    };
    // A workspace with a new chat on a branch, not focused unless asked.
    assert_eq!(
        one(
            "workspace",
            "new ../app --prompt fix --branch fix-login -m gpt-x"
        ),
        AppAction::NewWorkspace {
            folder: Some("../app".into()),
            name: None,
            open: Some(Open::Chat(Chat::New(NewChat {
                prompt: Some("fix".into()),
                model: Some("gpt-x".into()),
                branch: Some("fix-login".into()),
                ..Default::default()
            }))),
            focus: false,
            label: None,
        }
    );
    assert!(matches!(
        one("workspace", "new --focus --name Review"),
        AppAction::NewWorkspace {
            focus: true,
            open: None,
            folder: None,
            ..
        }
    ));
    // tab open defaults to a terminal; browser addresses become web addresses.
    assert_eq!(
        one("tab", "open --pane p1 --browser example.com"),
        AppAction::OpenTab {
            workspace: None,
            pane: Some("p1".into()),
            open: Open::Browser("https://example.com".into()),
            focus: false,
            label: None,
        }
    );
    assert!(matches!(
        one("tab", "open"),
        AppAction::OpenTab {
            open: Open::Terminal { cwd: None },
            ..
        }
    ));
    assert_eq!(
        one("pane", "split bottom --tab t1"),
        AppAction::Split {
            pane: None,
            tab: Some("t1".into()),
            edge: Edge::Bottom,
            open: None,
            focus: false,
            label: None,
        }
    );
    assert_eq!(
        one("tab", "type t1 npm run dev"),
        AppAction::Type {
            tab: "t1".into(),
            text: "npm run dev".into(),
            run: false,
        }
    );
    assert_eq!(
        one("pane", "resize p2 0.3"),
        AppAction::Resize {
            pane: "p2".into(),
            ratio: 0.3,
        }
    );
    assert!(parse("tab", "close t1 --json").unwrap().json);
    let batch = parse(
        "actions",
        r#"[{"action":"new_workspace","open":{"chat":{"prompt":"go","worktree":"/w"}}},{"action":"focus","pane":"p"}]"#,
    )
    .unwrap();
    assert_eq!(batch.actions.len(), 2);
    for (command, refused) in [
        ("workspace", "new --agent codex"),
        ("workspace", "new --browser a.com --terminal"),
        ("pane", "split middle"),
        ("pane", "resize p1 wide"),
        ("tab", "type t1"),
        ("tab", "fly"),
        ("tab", "open --line 3"),
        ("actions", "[{\"action\":\"explode\"}]"),
    ] {
        assert!(parse(command, refused).is_err(), "{command} {refused}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ht2_actions_start_chats_in_the_background_and_return_the_ids_made() {
    use margin_core::app_actions::{ActionResult, AppActionBatch};
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let peer = root.join("codex.py");
    fs::write(&peer, include_str!("fixtures/codex.py")).unwrap();
    fs::set_permissions(&peer, fs::Permissions::from_mode(0o755)).unwrap();
    let repo = root.join("project");
    fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "-b", "main"][..],
        &["config", "user.name", "Margin test"],
        &["config", "user.email", "test@example.invalid"],
    ] {
        git::output(&repo, args).unwrap();
    }
    fs::write(repo.join("README.md"), "hi\n").unwrap();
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
    // The window: it records each batch and answers with a result naming what it made.
    let window: Arc<Mutex<Vec<UiRequest>>> = Arc::default();
    let server = Server::bind(&data).await.unwrap();
    let (seen, answering) = (window.clone(), service.clone());
    tokio::spawn(server.run(service.clone(), move |request| {
        if let UiRequest::AppActions { batch, .. } = &request {
            let results = batch
                .actions
                .iter()
                .map(|numbered| ActionResult {
                    index: numbered.index,
                    ok: true,
                    summary: "Made it.".into(),
                    workspace: Some("w1".into()),
                    ..Default::default()
                })
                .collect();
            answering.app_actions_done(&batch.id, results).unwrap();
        }
        seen.lock().unwrap().push(request)
    }));
    let ask = |request: Request| {
        let data = data.clone();
        tokio::task::spawn_blocking(move || call(&data, &request))
    };
    let actions = serde_json::from_value(serde_json::json!([
        {"action": "new_workspace", "folder": repo, "open": {"chat": {"prompt": "Fix login", "branch": "fix-login"}}},
        {"action": "new_workspace", "open": {"chat": {"agent": "nope"}}},
    ]))
    .unwrap();
    let reply = ask(Request::Actions {
        actions,
        folder: root.to_string_lossy().into(),
        terminal: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    let results: Vec<ActionResult> = serde_json::from_value(reply).unwrap();
    assert_eq!(results.len(), 2, "{results:?}");
    assert!(results[0].ok && results[0].workspace.as_deref() == Some("w1"));
    assert!(
        !results[1].ok && results[1].summary.contains("no agent \"nope\""),
        "{results:?}"
    );

    // The thread exists on its new branch, in its own worktree, and got its prompt.
    let threads = service.state().unwrap().tasks;
    assert_eq!(threads.len(), 1);
    let thread = &threads[0];
    assert_eq!(thread.branch, "fix-login");
    assert_eq!(thread.title, "Fix login");
    assert_ne!(thread.worktree_path, thread.repo_path);
    assert!(thread
        .messages
        .iter()
        .any(|m| m.role == "user" && m.text == "Fix login"));
    // The window only sees the thread's ID, in a workspace in the thread's folder, unfocused.
    let requests = window.lock().unwrap().clone();
    let [UiRequest::AppActions { batch, .. }] = requests.as_slice() else {
        panic!("{requests:?}");
    };
    let AppActionBatch { actions, .. } = batch;
    assert_eq!(actions.len(), 1);
    let sent = serde_json::to_value(&actions[0]).unwrap();
    assert_eq!(sent["open"], serde_json::json!({"chat": thread.id}));
    assert_eq!(sent["focus"], false);
    assert_eq!(
        sent["folder"],
        fs::canonicalize(&repo).unwrap().to_string_lossy().as_ref()
    );

    // A second chat on the same branch works in the checkout already on it.
    let actions = serde_json::from_value(serde_json::json!([
        {"action": "open_tab", "workspace": "w1", "open": {"chat": {"folder": repo, "branch": "fix-login"}}},
    ]))
    .unwrap();
    ask(Request::Actions {
        actions,
        folder: root.to_string_lossy().into(),
        terminal: None,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    let threads = service.state().unwrap().tasks;
    let second = threads.iter().find(|t| t.id != thread.id).unwrap();
    assert_eq!(second.worktree_path, thread.worktree_path);

    // A chat started in the background asks the window not to switch to it.
    window.lock().unwrap().clear();
    ask(Request::Chat {
        folder: repo.to_string_lossy().into(),
        prompt: String::new(),
        model: None,
        agent: None,
        branch: None,
        new_worktree: false,
        terminal: None,
        background: true,
    })
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    assert!(matches!(
        window.lock().unwrap().as_slice(),
        [UiRequest::ShowChat {
            background: true,
            terminal: None,
            ..
        }]
    ));
}

#[test]
fn updates_install_only_what_the_release_key_signed() {
    use margin_core::cli::update::verify;
    // Made with `tauri signer`, as the release workflow signs.
    let key = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDkwRTVFNDFBRDY0MUZEMTUKUldRVi9VSFdHdVRsa0IvcTI1a2Z2ek9nbHZuZFBqR29tVjJSb0k1aGpzSWJhdlBRZVR5aHBueUQK";
    let signature = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRVi9VSFdHdVRsa0FtWmx5UVUwV0hUWGRITVQ4dnZnZmJhMGxZVEVKcGhZa0FJYUJXUjdsV2YzSEZlRG1yZ0dxUU9YM0VYZHppOWdKTXE2SVQ4RkR5WVBrYU9vUUZXQ1FvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3NjI4NTM5CWZpbGU6cGF5bG9hZApKQXR2NnJ1RVVtM2tWTzRmcmN2eDAzU2gvSlBsN3hvZnk2eUF5aDVxczBoU3JLNTE5ZmxWRkFUV0dBYWJHSGpKZnZoWStKMm9nMDUza2x3ZFpvc29EZz09Cg==";
    let payload = b"ht2 update test payload\n";
    assert!(verify(payload, signature, key).is_ok());
    assert!(verify(b"ht2 update test payload!\n", signature, key).is_err());
    // The real release key did not sign it.
    let release: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let release_key = release["plugins"]["updater"]["pubkey"].as_str().unwrap();
    assert!(verify(payload, signature, release_key).is_err());
    assert!(verify(payload, "not base64!", key).is_err());
}

#[test]
fn update_versions_compare_as_numbers() {
    use margin_core::cli::update::newer;
    assert!(newer("0.1.10", "0.1.9"));
    assert!(!newer("0.1.9", "0.1.10"));
    assert!(!newer("0.1.9", "0.1.9"));
    assert!(newer("v0.2", "0.1.99"));
    assert!(newer("0.1.1", "0.1"));
}

#[test]
fn login_services_quote_paths_with_spaces_and_markup() {
    use margin_core::cli::service::{launch_agent, systemd_unit};
    use std::path::Path;
    let exe = Path::new("/home/me/My Apps/ht2");
    let data = Path::new("/home/me/data & \"more\"");
    let unit = systemd_unit(exe, data, "/usr/bin:/home/me/.local/bin");
    assert!(
        unit.contains("ExecStart=\"/home/me/My Apps/ht2\" --cli daemon\n"),
        "{unit}"
    );
    assert!(
        unit.contains("Environment=\"HT2_DATA_DIR=/home/me/data & \\\"more\\\"\"\n"),
        "{unit}"
    );
    assert!(
        unit.contains("Environment=\"PATH=/usr/bin:/home/me/.local/bin\"\n"),
        "{unit}"
    );
    let plist = launch_agent(exe, data, "/usr/bin");
    assert!(plist.contains("<string>/home/me/My Apps/ht2</string>"));
    assert!(plist.contains("<string>/home/me/data &amp; \"more\"</string>"));
    assert!(!plist.contains("data & "));
}
