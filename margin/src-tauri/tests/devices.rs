#![cfg(unix)]
//! The window keeps a connection to every daemon in the group and sends each call to the
//! daemon that owns what it names.
use ht2_client::{
    layout::{self, Tab, Workspace, Workspaces},
    model::AppState,
    protocol::{Call, Device, DeviceKind, Event, PairingCode, Scope, VersionedWorkspaces},
    tailnet::Identity,
    transport::LocalSocket,
    Client,
};
use margin_core::{
    daemon::Daemon,
    devices::{Connect, Devices, Listener},
};
use serde_json::Value;
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

struct Running {
    daemon: Arc<Daemon>,
    local: Client,
    socket: String,
}

async fn running(data: &Path) -> Running {
    let socket = LocalSocket::address(data);
    let listener = LocalSocket::listen(&socket).await.unwrap();
    let daemon = Daemon::open(data.to_path_buf(), None).unwrap();
    tokio::spawn(daemon.clone().serve(listener));
    daemon.listen_on("127.0.0.1:0", None).await.unwrap();
    let local = Client::connect(&LocalSocket, &socket, device("cli"), vec![], None)
        .await
        .unwrap();
    Running {
        daemon,
        local,
        socket,
    }
}

fn device(id: &str) -> Device {
    Device {
        id: id.into(),
        name: id.into(),
        kind: DeviceKind::Desktop,
    }
}

/// What the window heard, by device.
#[derive(Default)]
struct Heard(Mutex<Vec<(String, Event)>>);

impl Listener for Heard {
    fn event(&self, device: &str, _primary: bool, event: Event) {
        self.0.lock().unwrap().push((device.into(), event));
    }
    fn devices_changed(&self) {}
}

/// The window of A's computer, A being paired with B.
async fn window(a: &Running, data: &Path, heard: Arc<Heard>) -> Arc<Devices> {
    let socket = a.socket.clone();
    let local: Connect = Arc::new(move || {
        let socket = socket.clone();
        Box::pin(async move {
            Client::connect(&LocalSocket, &socket, device("window"), vec![], None).await
        })
    });
    let identity = Arc::new(Identity::load_or_create(data).unwrap());
    let devices = Devices::new(
        device("window"),
        identity,
        Some(local),
        Default::default(),
        heard,
    );
    devices.refresh().await.unwrap();
    devices
}

async fn pair(a: &Running, b: &Running) {
    let made: PairingCode = a
        .local
        .call_as(Call::PairingCode { scope: Scope::Full })
        .await
        .unwrap();
    b.local.call(Call::Join { code: made.code }).await.unwrap();
}

/// The IDs of a daemon's workspaces.
async fn on(client: &Client) -> Vec<String> {
    let spaces: VersionedWorkspaces = client.call_as(Call::Workspaces).await.unwrap();
    spaces
        .state
        .workspaces
        .into_iter()
        .map(|space: Workspace| space.id)
        .collect()
}

async fn state(client: &Client, session: String) -> Result<Value, String> {
    client
        .call(Call::TerminalState {
            session_id: session,
        })
        .await
}

async fn eventually(mut check: impl FnMut() -> bool) -> bool {
    for _ in 0..100 {
        if check() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_go_to_the_device_that_owns_the_thread_terminal_or_workspace() {
    let dirs = [(); 2].map(|_| tempfile::tempdir().unwrap());
    let a = running(dirs[0].path()).await;
    let b = running(dirs[1].path()).await;
    pair(&a, &b).await;
    let heard = Arc::new(Heard::default());
    let devices = window(&a, dirs[0].path(), heard.clone()).await;
    let (a_key, b_key) = (
        a.daemon.group.key().to_string(),
        b.daemon.group.key().to_string(),
    );

    // Both daemons are listed and connected, this computer's first.
    let listed = devices.list();
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(
        (listed[0].key.as_str(), listed[0].this),
        (a_key.as_str(), true)
    );
    assert_eq!(
        (listed[1].key.as_str(), listed[1].this),
        (b_key.as_str(), false)
    );
    assert!(listed.iter().all(|device| device.connected), "{listed:?}");

    // A workspace saved for B is B's alone, and B's change reaches the window as B's.
    let folder = tempfile::tempdir().unwrap();
    let folder_text = folder.path().to_string_lossy().to_string();
    let tab = Tab::terminal(None);
    let space = layout::new_workspace(&folder_text, tab.clone());
    let before: VersionedWorkspaces = b.local.call_as(Call::Workspaces).await.unwrap();
    devices
        .call(
            Some(&b_key),
            Call::SetWorkspaces {
                base: before.version,
                state: Workspaces {
                    workspaces: vec![space.clone()],
                    active: space.id.clone(),
                },
            },
        )
        .await
        .unwrap();
    assert_eq!(on(&b.local).await, vec![space.id.clone()]);
    assert!(!on(&a.local).await.contains(&space.id));
    assert!(
        eventually(|| heard.0.lock().unwrap().iter().any(|(from, event)| {
            matches!(event, Event::Workspaces(spaces) if from == &b_key
                && spaces.state.get(&space.id).is_some())
        }))
        .await,
        "the window did not hear B's workspaces as B's"
    );
    assert_eq!(
        devices.workspace_owner(&space.id).as_deref(),
        Some(b_key.as_str())
    );
    let all = devices.workspaces().await.unwrap();
    let devices_listed: Vec<_> = all.iter().map(|spaces| spaces.device.as_str()).collect();
    assert_eq!(devices_listed, [a_key.as_str(), b_key.as_str()]);

    // A terminal for the tab of B's workspace opens on B, found by its tab, and typing
    // into it, by its session alone, reaches B.
    let session: String = serde_json::from_value(
        devices
            .call(
                None,
                Call::OpenTerminal {
                    task_id: None,
                    folder: Some(folder_text.clone()),
                    cols: 80,
                    rows: 24,
                    path: None,
                    line: None,
                    tab_id: Some(tab.id.clone()),
                },
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(state(&b.local, session.clone()).await.is_ok());
    assert!(state(&a.local, session.clone()).await.is_err());
    devices
        .call(
            None,
            Call::WriteTerminal {
                session_id: session.clone(),
                data: "echo routed-to-b\r".into(),
            },
        )
        .await
        .unwrap();
    assert!(
        eventually(|| heard.0.lock().unwrap().iter().any(|(from, event)| {
            matches!(event, Event::Terminal(output) if from == &b_key
                && output.session_id == session
                && String::from_utf8_lossy(&output.data).contains("routed-to-b"))
        }))
        .await,
        "B's terminal did not echo what was typed through the window"
    );

    // A thread made on B is renamed on B by its ID alone, and every device's threads
    // reach the window, each tagged with its device.
    let made = devices
        .call(
            Some(&b_key),
            Call::CreateTask {
                repo_path: String::new(),
                title: "On B".into(),
                model: None,
                options: None,
                harness: None,
                effort: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(made["device"], Value::String(b_key.clone()));
    let id = made["id"].as_str().unwrap().to_string();
    devices
        .call(
            None,
            Call::RenameTask {
                task_id: id.clone(),
                title: "Renamed on B".into(),
            },
        )
        .await
        .unwrap();
    let titles = |state: AppState| {
        state
            .tasks
            .into_iter()
            .map(|task| (task.id, task.title))
            .collect::<Vec<_>>()
    };
    let on_b = titles(b.local.call_as(Call::State).await.unwrap());
    assert!(
        on_b.contains(&(id.clone(), "Renamed on B".into())),
        "{on_b:?}"
    );
    let on_a = titles(a.local.call_as(Call::State).await.unwrap());
    assert!(!on_a.iter().any(|(task, _)| task == &id), "{on_a:?}");
    let merged = devices.state().await.unwrap();
    let tagged: Vec<_> = merged["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|task| task["id"] == Value::String(id.clone()))
        .map(|task| task["device"].clone())
        .collect();
    assert_eq!(tagged, [Value::String(b_key.clone())]);

    // Folder calls without a device, such as completing a path, stay on this computer.
    let a_home: Value = devices
        .call(
            None,
            Call::CompletePath {
                input: dirs[0].path().to_string_lossy().into(),
                base: None,
                files: false,
            },
        )
        .await
        .unwrap();
    assert!(a_home["target"].is_object(), "{a_home}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_does_not_answer_stays_listed_with_the_reason() {
    let data = tempfile::tempdir().unwrap();
    // A paired with a daemon whose port nothing listens on any more.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = closed.local_addr().unwrap().to_string();
    drop(closed);
    let group = serde_json::json!({
        "members": [{
            "key": "gone", "name": "Gone", "kind": "daemon", "address": address,
            "scope": "full", "revoked": false, "updated": 1
        }]
    });
    std::fs::write(data.path().join("group.json"), group.to_string()).unwrap();
    let a = running(data.path()).await;

    let devices = window(&a, data.path(), Arc::new(Heard::default())).await;
    let listed = devices.list();
    let gone = listed
        .iter()
        .find(|device| device.key == "gone")
        .expect("the device stays listed");
    assert_eq!(gone.name, "Gone");
    assert!(!gone.connected);
    assert!(gone.error.is_some(), "{listed:?}");
    let refused = devices
        .call(Some("gone"), Call::Workspaces)
        .await
        .unwrap_err();
    assert!(refused.starts_with("Could not reach Gone"), "{refused}");
    // This computer's workspaces still load without it.
    let all = devices.workspaces().await.unwrap();
    assert_eq!(all.len(), 1);
}

/// A phone's window: no daemon of its own, paired into nothing yet.
fn phone(data: &Path) -> Arc<Devices> {
    let identity = Arc::new(Identity::load_or_create(data).unwrap());
    let hello = Device {
        kind: DeviceKind::Phone,
        ..device("phone")
    };
    Devices::new(
        hello,
        identity,
        None,
        Default::default(),
        Arc::new(Heard::default()),
    )
}

async fn code(daemon: &Running, scope: Scope) -> String {
    let made: PairingCode = daemon
        .local
        .call_as(Call::PairingCode { scope })
        .await
        .unwrap();
    made.code
}

fn terminal_in(folder: &Path) -> Call {
    Call::OpenTerminal {
        task_id: None,
        folder: Some(folder.to_string_lossy().into()),
        cols: 80,
        rows: 24,
        path: None,
        line: None,
        tab_id: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_pairs_with_one_computer_and_reaches_the_whole_group_within_its_scope() {
    let dirs = [(); 4].map(|_| tempfile::tempdir().unwrap());
    let a = running(dirs[0].path()).await;
    let b = running(dirs[1].path()).await;
    pair(&a, &b).await;
    let (a_key, b_key) = (
        a.daemon.group.key().to_string(),
        b.daemon.group.key().to_string(),
    );

    // Before pairing there is nothing to call.
    let full = phone(dirs[2].path());
    assert!(!full.paired());
    assert!(full.call(None, Call::Workspaces).await.is_err());

    // Pairing with A lists both daemons, and B, which the phone never paired with,
    // answers it once A has told B about the phone.
    let group = full
        .pair(&code(&a, Scope::Full).await, "Oliver's iPhone")
        .await
        .unwrap();
    assert!(group
        .members
        .iter()
        .any(|member| member.name == "Oliver's iPhone" && member.address.is_none()));
    assert!(full.paired());
    let listed: Vec<_> = full.list().into_iter().map(|device| device.key).collect();
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(listed.contains(&a_key) && listed.contains(&b_key));
    let mut on_b = Err(String::new());
    for _ in 0..50 {
        on_b = full.call(Some(&b_key), terminal_in(dirs[1].path())).await;
        if on_b.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let session: String = serde_json::from_value(on_b.unwrap()).unwrap();
    assert!(state(&b.local, session).await.is_ok());
    let all = full.workspaces().await.unwrap();
    assert_eq!(all.len(), 2);

    // A phone paired with read scope sees workspaces but may not open a shell.
    let reader = phone(dirs[3].path());
    reader
        .pair(&code(&a, Scope::Read).await, "Reader")
        .await
        .unwrap();
    assert!(reader.call(Some(&a_key), Call::Workspaces).await.is_ok());
    let refused = reader
        .call(Some(&a_key), terminal_in(dirs[0].path()))
        .await
        .unwrap_err();
    assert!(refused.contains("scope"), "{refused}");

    // A code works once.
    let used = code(&a, Scope::Full).await;
    phone(tempfile::tempdir().unwrap().path())
        .pair(&used, "First")
        .await
        .unwrap();
    let again = phone(tempfile::tempdir().unwrap().path())
        .pair(&used, "Second")
        .await
        .unwrap_err();
    assert!(again.contains("wrong, used or expired"), "{again}");
}
