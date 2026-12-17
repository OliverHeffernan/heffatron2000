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
            folder: canonical_repo.clone(),
            terminal: Some("terminal-2".into()),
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
