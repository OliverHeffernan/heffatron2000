#![cfg(unix)]
use ht2_client::{
    connection::RequestHandler,
    model::AppState,
    protocol::{
        Call, Capability, ClientRequest, ConfigFiles, DaemonFrame, Device, DeviceKind, Event,
        Refusal, Welcome, PROTOCOL_VERSION,
    },
    transport::LocalSocket,
    Client,
};
use margin_core::daemon::Daemon;
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::broadcast::Receiver,
};

fn desktop() -> Device {
    Device {
        id: "desktop-1".into(),
        name: "Test desktop".into(),
        kind: DeviceKind::Desktop,
    }
}

async fn start(data: &Path) -> (Arc<Daemon>, String) {
    let address = LocalSocket::address(data);
    let listener = LocalSocket::listen(&address).await.unwrap();
    let daemon = Daemon::open(data.to_path_buf(), None).unwrap();
    tokio::spawn(daemon.clone().serve(listener));
    (daemon, address)
}

/// Reads terminal output for `session` until it contains `text`.
async fn output_until(events: &mut Receiver<Event>, session: &str, text: &str) -> String {
    let mut output = Vec::new();
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Event::Terminal(event) = events.recv().await.unwrap() {
                if event.session_id == session {
                    output.extend_from_slice(&event.data);
                    if String::from_utf8_lossy(&output).contains(text) {
                        return;
                    }
                }
            }
        }
    })
    .await;
    let output = String::from_utf8_lossy(&output).into_owned();
    assert!(waited.is_ok(), "no {text:?} in terminal output: {output:?}");
    output
}

/// Sends raw lines, as a client of another version would, and returns the replies.
async fn raw(address: &str, lines: &[&str], replies: usize) -> Vec<String> {
    let stream = UnixStream::connect(address).await.unwrap();
    let (read, mut write) = stream.into_split();
    for line in lines {
        write
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
    }
    let mut read = BufReader::new(read).lines();
    let mut got = Vec::new();
    while got.len() < replies {
        let line = tokio::time::timeout(Duration::from_secs(10), read.next_line())
            .await
            .expect("the daemon answers")
            .unwrap()
            .expect("the connection stays open");
        got.push(line);
    }
    got
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_opened_by_one_client_streams_to_every_client() {
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (daemon, address) = start(data.path()).await;

    let desktop = Client::connect(&LocalSocket, &address, desktop(), vec![], None)
        .await
        .unwrap();
    let phone = Client::connect(
        &LocalSocket,
        &address,
        Device {
            id: "phone-1".into(),
            name: "Test phone".into(),
            kind: DeviceKind::Phone,
        },
        vec![],
        None,
    )
    .await
    .unwrap();
    assert_eq!(desktop.welcome.protocol, PROTOCOL_VERSION);
    assert_eq!(desktop.welcome.daemon, *daemon.device());
    assert_eq!(desktop.welcome.daemon.kind, DeviceKind::Daemon);
    // A daemon has no window, so no browser tabs or system dialogs.
    assert!(!desktop.welcome.capabilities.contains(&Capability::Browser));
    assert!(desktop
        .welcome
        .capabilities
        .contains(&Capability::Terminals));

    let state: AppState = desktop.call_as(Call::State).await.unwrap();
    assert!(state.tasks.is_empty());

    let mut phone_events = phone.events();
    let session: String = desktop
        .call_as(Call::OpenTerminal {
            task_id: None,
            folder: Some(folder.path().to_string_lossy().into()),
            cols: 80,
            rows: 24,
            path: None,
            line: None,
            tab_id: None,
        })
        .await
        .unwrap();
    // The typed command shows $((40+2)); only the shell running it prints 42.
    desktop
        .call(Call::WriteTerminal {
            session_id: session.clone(),
            data: "echo daemon-$((40+2))\r".into(),
        })
        .await
        .unwrap();
    output_until(&mut phone_events, &session, "daemon-42").await;

    let missing = desktop
        .call(Call::WriteTerminal {
            session_id: "no-such-terminal".into(),
            data: "x".into(),
        })
        .await;
    assert!(missing.is_err());

    // A phone has no folders of its own, so "~" is the daemon's home.
    let at_home: String = desktop
        .call_as(Call::OpenTerminal {
            task_id: None,
            folder: Some("~".into()),
            cols: 80,
            rows: 24,
            path: None,
            line: None,
            tab_id: None,
        })
        .await
        .unwrap();
    desktop
        .call(Call::WriteTerminal {
            session_id: at_home.clone(),
            // As above, the echoed command shows $(pwd -P); only the shell expands it. Shells
            // may print escape sequences of their own around a command's output.
            data: "echo \"home:$(pwd -P):end\"\r".into(),
        })
        .await
        .unwrap();
    let home = std::fs::canonicalize(std::env::var("HOME").unwrap()).unwrap();
    output_until(
        &mut phone_events,
        &at_home,
        &format!("home:{}:end", home.display()),
    )
    .await;

    // A window that quits takes its shells with it, since it cannot reattach to them.
    drop(desktop);
    let closed = tokio::time::timeout(Duration::from_secs(10), async {
        while phone
            .call(Call::TerminalState {
                session_id: session.clone(),
            })
            .await
            .is_ok()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(
        closed.is_ok(),
        "the shell outlived the client that opened it"
    );
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clients_of_other_versions_get_answers_not_dropped_connections() {
    let data = tempfile::tempdir().unwrap();
    let (_daemon, address) = start(data.path()).await;
    let hello = serde_json::json!({
        "protocol": PROTOCOL_VERSION,
        "device": { "id": "d", "name": "Newer", "kind": "watch" },
    })
    .to_string();

    // A newer client: an unknown device kind is accepted, and a call this daemon does not
    // know gets an error reply on its ID, after which the connection keeps working.
    let replies = raw(
        &address,
        &[
            &hello,
            r#"{"type":"call","id":7,"call":{"call":"teleport","to":"mars"}}"#,
            r#"{"type":"call","id":8,"call":{"call":"harnesses"}}"#,
        ],
        3,
    )
    .await;
    let welcome: Welcome = serde_json::from_str(&replies[0]).unwrap();
    assert_eq!(welcome.protocol, PROTOCOL_VERSION);
    let mut answered: Vec<DaemonFrame> = replies[1..]
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    answered.sort_by_key(|frame| match frame {
        DaemonFrame::Reply { id, .. } => *id,
        _ => u64::MAX,
    });
    match &answered[0] {
        DaemonFrame::Reply { id: 7, error, .. } => assert!(error.is_some()),
        other => panic!("expected an error reply to call 7, got {other:?}"),
    }
    match &answered[1] {
        DaemonFrame::Reply {
            id: 8,
            value: Some(value),
            error: None,
        } => assert!(value.as_array().is_some_and(|agents| !agents.is_empty())),
        other => panic!("expected the agents in reply to call 8, got {other:?}"),
    }

    // An older client is refused with a reason instead of a broken session.
    let old = r#"{"protocol":0,"device":{"id":"o","name":"Old","kind":"phone"}}"#;
    let refusal: Refusal = serde_json::from_str(&raw(&address, &[old], 1).await[0]).unwrap();
    assert!(
        refusal.refused.contains("Update the app"),
        "{}",
        refusal.refused
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_daemon_per_data_folder_survives_a_crash_and_keeps_its_identity() {
    let data = tempfile::tempdir().unwrap();
    let address = LocalSocket::address(data.path());
    let first = LocalSocket::listen(&address).await.unwrap();
    // A second daemon for the same folder is refused while the first listens.
    let second = LocalSocket::listen(&address).await;
    assert_eq!(
        second.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::AddrInUse)
    );
    // A daemon that crashed leaves its socket file behind; the next one replaces it.
    drop(first);
    assert!(data.path().join("daemon.sock").exists());
    LocalSocket::listen(&address).await.unwrap();

    let id = Daemon::open(data.path().to_path_buf(), None)
        .unwrap()
        .device()
        .id
        .clone();
    let again = Daemon::open(data.path().to_path_buf(), None).unwrap();
    assert_eq!(again.device().id, id);
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_requests_go_to_the_desktop_client_that_shows_browser_tabs() {
    let data = tempfile::tempdir().unwrap();
    let (daemon, address) = start(data.path()).await;
    let request = serde_json::json!({ "action": "read", "tab": "t1" });

    // With no client that shows browser tabs, the request fails instead of waiting.
    let phone = Client::connect(&LocalSocket, &address, desktop(), vec![], None)
        .await
        .unwrap();
    let alone = daemon.browser(&request).await;
    assert!(alone.unwrap_err().contains("app open"));

    // The desktop client answers what it was asked, echoed back with its own mark.
    let handler: RequestHandler = Arc::new(|request| {
        Box::pin(async move {
            match request {
                ClientRequest::Browser { request } => {
                    Ok(serde_json::json!({ "answered": request }))
                }
                ClientRequest::Unknown => Err("unknown".into()),
            }
        })
    });
    let browser = Client::connect(
        &LocalSocket,
        &address,
        desktop(),
        vec![Capability::Browser],
        Some(handler),
    )
    .await
    .unwrap();
    let answer = daemon.browser(&request).await.unwrap();
    assert_eq!(answer, serde_json::json!({ "answered": request }));

    // Once that client leaves, requests fail again rather than going to the phone.
    drop(browser);
    let gone = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if daemon.browser(&request).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(gone.is_ok());

    // A client can stop the daemon, which then reports that it was asked to.
    phone.call(Call::Shutdown).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), daemon.stopped())
        .await
        .expect("the daemon stops when asked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_job_changes_the_workspaces_with_no_window_open() {
    use ht2_client::protocol::{VersionedWorkspaces, WorkspacesEdit};
    let data = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let folder_path = folder.path().to_string_lossy().to_string();
    std::fs::write(
        config.path().join("init.lua"),
        format!(
            r#"heffatron.schedule.add({{
  name = "Nightly", on = heffatron.device.name, at = "03:00",
  run = function(job) heffatron.app.new_workspace({{ folder = {folder_path:?}, name = "Ran " .. job.at }}) end,
}})
heffatron.schedule.add({{
  name = "Elsewhere", on = "a-raspberry-pi", at = "03:00",
  run = function() heffatron.app.new_workspace({{ folder = {folder_path:?} }}) end,
}})"#
        ),
    )
    .unwrap();
    let (daemon, address) = start(data.path()).await;
    daemon.follow_config(config.path().to_path_buf());
    // A command-line client: no window, no browser tabs.
    let cli = Client::connect(
        &LocalSocket,
        &address,
        Device {
            id: "cli".into(),
            name: "ht2".into(),
            kind: DeviceKind::Cli,
        },
        vec![],
        None,
    )
    .await
    .unwrap();
    let mut events = cli.events();
    // The config loads in the background.
    let ran = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match cli
                .call(Call::RunJob {
                    name: "Nightly".into(),
                })
                .await
            {
                Ok(_) => return,
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    })
    .await;
    assert!(ran.is_ok(), "the job never ran");
    // A job addressed to another device does not run here.
    let elsewhere = cli
        .call(Call::RunJob {
            name: "Elsewhere".into(),
        })
        .await
        .unwrap_err();
    assert!(elsewhere.contains("other devices"), "{elsewhere}");
    let spaces: VersionedWorkspaces = cli.call_as(Call::Workspaces).await.unwrap();
    let made = &spaces.state.workspaces[0];
    assert_eq!(
        made.folder,
        std::fs::canonicalize(folder.path())
            .unwrap()
            .to_string_lossy()
    );
    assert!(made.name.starts_with("Ran 20"), "{}", made.name);
    // Clients hear about it, and agents see it in their context.
    let heard = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(Event::Workspaces(seen)) = events.recv().await {
                return seen;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(heard.version, spaces.version);
    let report = daemon.service().layout().unwrap();
    assert_eq!(report["workspaces"][0]["id"], made.id.as_str());

    // An edit made from an older version is refused, with the workspaces as they are.
    let stale: WorkspacesEdit = cli
        .call_as(Call::SetWorkspaces {
            base: spaces.version - 1,
            state: Default::default(),
        })
        .await
        .unwrap();
    assert!(!stale.accepted);
    assert_eq!(stale.state.unwrap(), spaces.state);
    let current: WorkspacesEdit = cli
        .call_as(Call::SetWorkspaces {
            base: spaces.version,
            state: Default::default(),
        })
        .await
        .unwrap();
    assert!(current.accepted);
    assert_eq!(current.version, spaces.version + 1);
    // They survive the daemon.
    daemon.shutdown().await;
    drop(cli);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(data.path().join("workspaces.json")).unwrap())
            .unwrap();
    assert_eq!(saved["version"], current.version);
}

#[tokio::test(flavor = "multi_thread")]
async fn app_actions_type_into_the_terminal_a_window_shows_in_that_tab() {
    use ht2_client::{layout, protocol::VersionedWorkspaces};
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (daemon, address) = start(data.path()).await;
    let window = Client::connect(&LocalSocket, &address, desktop(), vec![], None)
        .await
        .unwrap();
    let shell = layout::Tab::terminal(None);
    let tab = shell.id.clone();
    let state = layout::Workspaces {
        workspaces: vec![layout::new_workspace(
            &folder.path().to_string_lossy(),
            shell,
        )],
        active: String::new(),
    };
    let spaces: VersionedWorkspaces = window.call_as(Call::Workspaces).await.unwrap();
    window
        .call(Call::SetWorkspaces {
            base: spaces.version,
            state,
        })
        .await
        .unwrap();
    let mut events = window.events();
    let session: String = window
        .call_as(Call::OpenTerminal {
            task_id: None,
            folder: Some(folder.path().to_string_lossy().into()),
            cols: 80,
            rows: 24,
            path: None,
            line: None,
            tab_id: Some(tab.clone()),
        })
        .await
        .unwrap();
    let results: serde_json::Value = window
        .call_as(Call::ApplyActions {
            actions: serde_json::json!([{ "index": 0, "action": "type", "tab": tab, "text": "echo typed-$((40+2))" }]),
        })
        .await
        .unwrap();
    assert_eq!(results[0]["ok"], true, "{results}");
    // Typed at the prompt without Enter, so the sum is never worked out.
    output_until(&mut events, &session, "typed-$((40+2))").await;
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_device_shows_its_own_workspace_and_keeps_its_own_preferences() {
    use ht2_client::{
        layout::{Workspace, Workspaces},
        protocol::{Preferences, VersionedWorkspaces, WorkspacesEdit},
    };
    let data = tempfile::tempdir().unwrap();
    let (daemon, address) = start(data.path()).await;
    let device = |id: &str| Device {
        id: id.into(),
        name: id.into(),
        kind: DeviceKind::Desktop,
    };
    let laptop = Client::connect(&LocalSocket, &address, device("laptop"), vec![], None)
        .await
        .unwrap();
    let space = |id: &str| Workspace {
        id: id.into(),
        name: id.into(),
        folder: "/".into(),
        layout: None,
        opened_by: None,
    };
    let two = Workspaces {
        workspaces: vec![space("one"), space("two")],
        active: "two".into(),
    };
    let made: WorkspacesEdit = laptop
        .call_as(Call::SetWorkspaces {
            base: 0,
            state: two.clone(),
        })
        .await
        .unwrap();
    assert!(made.accepted);

    // A new device starts on the workspace the last device used showed.
    let desk = Client::connect(&LocalSocket, &address, device("desk"), vec![], None)
        .await
        .unwrap();
    let seen: VersionedWorkspaces = desk.call_as(Call::Workspaces).await.unwrap();
    assert_eq!(seen.state.active, "two");
    let mut laptop_events = laptop.events();

    // Switching workspace on one device, even from an old version, leaves the other where
    // it was and changes nothing they share.
    let switched: WorkspacesEdit = desk
        .call_as(Call::SetWorkspaces {
            base: 0,
            state: Workspaces {
                active: "one".into(),
                ..two.clone()
            },
        })
        .await
        .unwrap();
    assert!(switched.accepted);
    assert_eq!(switched.version, made.version);
    assert_eq!(on(&desk).await, "one");
    assert_eq!(on(&laptop).await, "two");

    // A shared change reaches both, each still on its own workspace.
    let renamed = Workspaces {
        workspaces: vec![
            space("one"),
            Workspace {
                name: "Two".into(),
                ..space("two")
            },
        ],
        active: "one".into(),
    };
    let edit: WorkspacesEdit = desk
        .call_as(Call::SetWorkspaces {
            base: made.version,
            state: renamed,
        })
        .await
        .unwrap();
    assert!(edit.accepted);
    let heard = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(Event::Workspaces(spaces)) = laptop_events.recv().await {
                return spaces;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(heard.state.workspaces[1].name, "Two");
    assert_eq!(heard.state.active, "two");

    // A device's own preferences stay on it; shared ones reach every device.
    set(&laptop, "sidebar.width", 300.into(), false)
        .await
        .unwrap();
    set(&desk, "sidebar.width", 200.into(), false)
        .await
        .unwrap();
    set(&desk, "draft.t1", "Half a thought".into(), true)
        .await
        .unwrap();
    let heard = tokio::time::timeout(Duration::from_secs(5), async {
        let mut keys = Vec::new();
        loop {
            if let Ok(Event::Preference(change)) = laptop_events.recv().await {
                keys.push((change.key.clone(), change.value.clone()));
                if change.key == "draft.t1" {
                    return keys;
                }
            }
        }
    })
    .await
    .unwrap();
    // The laptop hears its own width and the shared draft, never the desk's width.
    assert_eq!(
        heard,
        vec![
            ("sidebar.width".to_string(), Some(300.into())),
            ("draft.t1".to_string(), Some("Half a thought".into())),
        ]
    );
    let prefs: Preferences = laptop.call_as(Call::Preferences).await.unwrap();
    assert_eq!(prefs.device["sidebar.width"], 300);
    assert_eq!(prefs.shared["draft.t1"], "Half a thought");

    // Both survive the daemon, and so does where each device was.
    daemon.shutdown().await;
    drop((laptop, desk));
    let again = Daemon::open(data.path().to_path_buf(), None).unwrap();
    let prefs = again.preferences("desk");
    assert_eq!(prefs.device["sidebar.width"], 200);
    assert_eq!(prefs.shared["draft.t1"], "Half a thought");
    assert_eq!(again.workspaces_for("desk").state.active, "one");
    assert_eq!(again.workspaces_for("laptop").state.active, "two");
    // Forgetting a draft removes it.
    again
        .set_preference("desk", "draft.t1".into(), None, true)
        .unwrap();
    let prefs = again.preferences("desk");
    assert!(!prefs.shared.contains_key("draft.t1"));
}

async fn on(client: &Client) -> String {
    let spaces: ht2_client::protocol::VersionedWorkspaces =
        client.call_as(Call::Workspaces).await.unwrap();
    spaces.state.active
}

async fn set(
    client: &Client,
    key: &str,
    value: serde_json::Value,
    shared: bool,
) -> Result<serde_json::Value, String> {
    client
        .call(Call::SetPreference {
            key: key.into(),
            value: Some(value),
            shared,
        })
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_shell_outlives_its_window_and_a_new_one_sees_its_screen() {
    use ht2_client::{
        layout,
        model::TerminalScreen,
        protocol::{VersionedWorkspaces, WorkspacesEdit},
    };
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let folder_path = folder.path().to_string_lossy().to_string();
    let (daemon, address) = start(data.path()).await;
    let shell = layout::Tab::terminal(None);
    let tab = shell.id.clone();
    let untouched = layout::Tab::terminal(None);
    let untouched_id = untouched.id.clone();
    let mut workspace = layout::new_workspace(&folder_path, shell);
    let mut other = layout::new_workspace(&folder_path, untouched);
    other.id = "other".into();
    workspace.id = "main".into();
    let window = Client::connect(&LocalSocket, &address, desktop(), vec![], None)
        .await
        .unwrap();
    let made: WorkspacesEdit = window
        .call_as(Call::SetWorkspaces {
            base: 0,
            state: layout::Workspaces {
                workspaces: vec![workspace.clone(), other],
                active: "main".into(),
            },
        })
        .await
        .unwrap();
    let open = |cols: u16, rows: u16| Call::OpenTerminal {
        task_id: None,
        folder: Some(folder_path.clone()),
        cols,
        rows,
        path: None,
        line: None,
        tab_id: Some(tab.clone()),
    };
    let mut events = window.events();
    let session: String = window.call_as(open(100, 30)).await.unwrap();
    window
        .call(Call::WriteTerminal {
            session_id: session.clone(),
            data: "echo first-$((40+2))\r".into(),
        })
        .await
        .unwrap();
    output_until(&mut events, &session, "first-42").await;
    // The window quits; the shell keeps running.
    drop(events);
    drop(window);
    tokio::time::sleep(Duration::from_millis(500)).await;

    let window = Client::connect(&LocalSocket, &address, desktop(), vec![], None)
        .await
        .unwrap();
    let again: String = window.call_as(open(100, 30)).await.unwrap();
    assert_eq!(again, session, "the tab gets its running shell back");
    let screen: TerminalScreen = window
        .call_as(Call::AttachTerminal {
            session_id: session.clone(),
            cols: 100,
            rows: 30,
        })
        .await
        .unwrap();
    let drawn = String::from_utf8_lossy(&screen.data);
    assert!(drawn.contains("first-42"), "{drawn:?}");
    assert_eq!((screen.cols, screen.rows), (100, 30));

    // A smaller viewer shrinks it; when that viewer goes, it grows back.
    let phone = Client::connect(
        &LocalSocket,
        &address,
        Device {
            id: "phone".into(),
            name: "Phone".into(),
            kind: DeviceKind::Phone,
        },
        vec![],
        None,
    )
    .await
    .unwrap();
    let small: TerminalScreen = phone
        .call_as(Call::AttachTerminal {
            session_id: session.clone(),
            cols: 40,
            rows: 20,
        })
        .await
        .unwrap();
    assert_eq!((small.cols, small.rows), (40, 20));
    phone
        .call(Call::DetachTerminal {
            session_id: session.clone(),
        })
        .await
        .unwrap();
    let back: TerminalScreen = window
        .call_as(Call::AttachTerminal {
            session_id: session.clone(),
            cols: 100,
            rows: 30,
        })
        .await
        .unwrap();
    assert_eq!((back.cols, back.rows), (100, 30));

    // An action types into a tab no window has opened, starting its shell.
    let mut events = window.events();
    let results: serde_json::Value = window
        .call_as(Call::ApplyActions {
            actions: serde_json::json!([{ "index": 0, "action": "type", "tab": untouched_id, "text": "echo unseen-$((1+1))", "run": true }]),
        })
        .await
        .unwrap();
    assert_eq!(results[0]["ok"], true, "{results}");
    let started: String = window
        .call_as(Call::OpenTerminal {
            task_id: None,
            folder: Some(folder_path.clone()),
            cols: 80,
            rows: 24,
            path: None,
            line: None,
            tab_id: Some(untouched_id.clone()),
        })
        .await
        .unwrap();
    output_until(&mut events, &started, "unseen-2").await;

    // Closing the tab, from any device, closes its shell.
    let spaces: VersionedWorkspaces = window.call_as(Call::Workspaces).await.unwrap();
    assert_eq!(spaces.version, made.version);
    let closed: WorkspacesEdit = window
        .call_as(Call::SetWorkspaces {
            base: spaces.version,
            state: layout::Workspaces {
                workspaces: vec![spaces.state.workspaces[1].clone()],
                active: "other".into(),
            },
        })
        .await
        .unwrap();
    assert!(closed.accepted);
    let gone = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let state = window
                .call(Call::TerminalState {
                    session_id: session.clone(),
                })
                .await;
            if state.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(gone.is_ok(), "the closed tab's shell kept running");
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_without_a_config_folder_reads_the_daemons_and_hears_it_change() {
    let (data, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = config.path();
    std::fs::create_dir(folder.join("themes")).unwrap();
    std::fs::write(folder.join("init.lua"), "require(\"themes.night\")\n").unwrap();
    std::fs::write(
        folder.join("themes/night.lua"),
        "heffatron.scheme = \"dark\"\n",
    )
    .unwrap();
    std::fs::write(folder.join("local.lua"), "-- this computer only\n").unwrap();
    let (daemon, address) = start(data.path()).await;
    daemon.follow_config(folder.to_path_buf());
    let phone = Device {
        id: "phone-1".into(),
        name: "Phone".into(),
        kind: DeviceKind::Phone,
    };
    let client = Client::connect(&LocalSocket, &address, phone, vec![], None)
        .await
        .unwrap();
    let mut events = client.events();

    let text = |files: &ConfigFiles, path: &str| {
        files
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.text.clone())
    };
    let read: ConfigFiles = client.call_as(Call::ConfigFiles).await.unwrap();
    assert_eq!(
        text(&read, "init.lua").as_deref(),
        Some("require(\"themes.night\")\n")
    );
    assert_eq!(
        text(&read, "themes/night.lua").as_deref(),
        Some("heffatron.scheme = \"dark\"\n")
    );
    // The folder is a Git repository, whose files and local.lua stay on this computer.
    assert!(read.commit.is_some());
    assert_eq!(text(&read, "local.lua"), None);
    assert!(
        read.files
            .iter()
            .all(|file| !file.path.starts_with(".git/")),
        "{:?}",
        read.files.iter().map(|file| &file.path).collect::<Vec<_>>()
    );

    std::fs::write(
        folder.join("themes/night.lua"),
        "heffatron.scheme = \"light\"\n",
    )
    .unwrap();
    let heard = tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(events.recv().await.unwrap(), Event::Config) {}
    })
    .await;
    assert!(heard.is_ok(), "no config event after a file changed");
    let again: ConfigFiles = client.call_as(Call::ConfigFiles).await.unwrap();
    assert_eq!(
        text(&again, "themes/night.lua").as_deref(),
        Some("heffatron.scheme = \"light\"\n")
    );
}
