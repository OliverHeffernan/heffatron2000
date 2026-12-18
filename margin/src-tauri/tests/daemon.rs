#![cfg(unix)]
use ht2_client::{
    model::AppState,
    protocol::{
        Call, Capability, DaemonFrame, Device, DeviceKind, Event, Refusal, Welcome,
        PROTOCOL_VERSION,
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

    let desktop = Client::connect(&LocalSocket, &address, desktop())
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
