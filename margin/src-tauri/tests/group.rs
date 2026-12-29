#![cfg(unix)]
//! Devices reach each other over the network transport; these daemons listen on loopback.
use ht2_client::{
    model::AppState,
    protocol::{Call, Device, DeviceKind, Group, Member, PairingCode, Scope},
    tailnet::{Identity, Tailnet},
    transport::LocalSocket,
    Client,
};
use margin_core::{daemon::Daemon, group::Membership};
use std::{path::Path, sync::Arc, time::Duration};

struct Running {
    daemon: Arc<Daemon>,
    local: Client,
    address: String,
}

async fn running(data: &Path) -> Running {
    let socket = LocalSocket::address(data);
    let listener = LocalSocket::listen(&socket).await.unwrap();
    let daemon = Daemon::open(data.to_path_buf(), None).unwrap();
    tokio::spawn(daemon.clone().serve(listener));
    let address = daemon.listen_on("127.0.0.1:0", None).await.unwrap();
    let device = Device {
        id: "cli".into(),
        name: "ht2".into(),
        kind: DeviceKind::Cli,
    };
    let local = Client::connect(&LocalSocket, &socket, device, vec![], None)
        .await
        .unwrap();
    Running {
        daemon,
        local,
        address,
    }
}

async fn code(of: &Running, scope: Scope) -> String {
    let made: PairingCode = of.local.call_as(Call::PairingCode { scope }).await.unwrap();
    made.code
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
async fn pairing_with_one_member_joins_the_whole_group_and_a_code_works_once() {
    let dirs = [(); 3].map(|_| tempfile::tempdir().unwrap());
    let a = running(dirs[0].path()).await;
    let b = running(dirs[1].path()).await;
    let c = running(dirs[2].path()).await;

    let from_a = code(&a, Scope::Full).await;
    let joined: Member = b
        .local
        .call_as(Call::Join {
            code: from_a.clone(),
        })
        .await
        .unwrap();
    assert_eq!(joined.key, a.daemon.group.key());
    assert_eq!(joined.address.as_deref(), Some(a.address.as_str()));
    // The code is used up.
    let again = c.local.call(Call::Join { code: from_a }).await.unwrap_err();
    assert!(again.contains("wrong, used or expired"), "{again}");

    // C joins through B, and A hears about C from B without pairing with it.
    let from_b = code(&b, Scope::Full).await;
    c.local.call(Call::Join { code: from_b }).await.unwrap();
    let c_key = c.daemon.group.key().to_string();
    assert!(
        eventually(|| a.daemon.group.scope_of(&c_key) == Some(Scope::Full)).await,
        "A never heard about C"
    );
    assert!(c.daemon.group.scope_of(a.daemon.group.key()).is_some());

    // Removing C on A removes it everywhere.
    a.local
        .call(Call::Unpair { key: c_key.clone() })
        .await
        .unwrap();
    assert!(
        eventually(|| b.daemon.group.scope_of(&c_key).is_none()).await,
        "B still trusts C"
    );
    let refused = c
        .daemon
        .dial(a.daemon.group.key(), &a.address)
        .await
        .unwrap()
        .call(Call::State)
        .await
        .unwrap_err();
    assert!(refused.contains("not in the group"), "{refused}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_gets_only_its_scope_and_nothing_before_pairing() {
    let data = tempfile::tempdir().unwrap();
    let phone_data = tempfile::tempdir().unwrap();
    let a = running(data.path()).await;
    let phone = Arc::new(Identity::load_or_create(phone_data.path()).unwrap());
    let address = format!("{}@{}", a.daemon.group.key(), a.address);
    let device = Device {
        id: "phone".into(),
        name: "Phone".into(),
        kind: DeviceKind::Phone,
    };
    let client = Client::connect(&Tailnet::new(phone.clone()), &address, device, vec![], None)
        .await
        .unwrap();
    let mut events = client.events();

    // Not a member: only pairing is allowed, and a wrong secret fails.
    let refused = client.call(Call::State).await.unwrap_err();
    assert!(refused.contains("not in the group"), "{refused}");
    let pair = |secret: String| Call::Pair {
        secret,
        name: "Phone".into(),
        address: Some("ignored:1".into()),
        kind: DeviceKind::Phone,
    };
    assert!(client.call(pair("guess".into())).await.is_err());
    // Events from before pairing never reached it.
    let folder = tempfile::tempdir().unwrap();
    let session: String = a
        .local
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
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(
        events.try_recv().is_err(),
        "an unpaired device heard events"
    );

    let made = code(&a, Scope::Read).await;
    let invitation = margin_core::group::Invitation::decode(&made).unwrap();
    // The link a phone's camera opens reads as the same code.
    let link = format!("{}{made}", margin_core::group::PAIR_LINK);
    assert_eq!(
        margin_core::group::Invitation::decode(&link).unwrap(),
        invitation
    );
    let group: Group = client.call_as(pair(invitation.secret)).await.unwrap();
    assert!(group
        .members
        .iter()
        .any(|member| member.key == a.daemon.group.key()));
    let added = a.daemon.group.member(&phone.fingerprint).unwrap();
    assert_eq!((added.scope, added.address), (Scope::Read, None));

    // Read scope: it sees threads and terminals, but cannot type or open one.
    let _: AppState = client.call_as(Call::State).await.unwrap();
    client
        .call(Call::AttachTerminal {
            session_id: session.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap();
    let typing = client
        .call(Call::WriteTerminal {
            session_id: session,
            data: "echo hi\r".into(),
        })
        .await
        .unwrap_err();
    assert!(typing.contains("scope"), "{typing}");

    // Removed, even its open connection is refused.
    a.local
        .call(Call::Unpair {
            key: phone.fingerprint.clone(),
        })
        .await
        .unwrap();
    assert!(client.call(Call::State).await.is_err());
    a.daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_reaches_only_the_daemon_whose_key_it_was_given() {
    let data = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let a = running(data.path()).await;
    let me = Arc::new(Identity::load_or_create(other.path()).unwrap());
    let wrong = format!("{}@{}", me.fingerprint, a.address);
    let device = Device {
        id: "x".into(),
        name: "x".into(),
        kind: DeviceKind::Desktop,
    };
    assert!(
        Client::connect(&Tailnet::new(me), &wrong, device, vec![], None)
            .await
            .is_err()
    );
}

#[test]
fn merging_keeps_the_newer_entry_and_removals_and_never_changes_this_daemon() {
    let data = tempfile::tempdir().unwrap();
    let membership = Membership::open(data.path(), "laptop").unwrap();
    let me = membership.key().to_string();
    let member = |key: &str, name: &str, revoked: bool, updated: i64| Member {
        key: key.into(),
        name: name.into(),
        kind: DeviceKind::Daemon,
        address: Some("pi:47820".into()),
        scope: Scope::Full,
        revoked,
        updated,
    };
    let pi = "a".repeat(64);
    let group = |members: Vec<Member>| Group {
        members,
        home: None,
        home_updated: 0,
    };
    assert!(membership.merge(group(vec![member(&pi, "pi", false, 10)])));
    // An older copy loses, so a member that had not heard of a rename cannot undo it.
    assert!(!membership.merge(group(vec![member(&pi, "old name", false, 5)])));
    assert_eq!(membership.member(&pi).unwrap().name, "pi");
    // A newer removal wins, and an older copy cannot bring the device back.
    assert!(membership.merge(group(vec![member(&pi, "pi", true, 20)])));
    assert!(!membership.merge(group(vec![member(&pi, "pi", false, 15)])));
    assert_eq!(membership.scope_of(&pi), None);
    // Another member cannot rename or remove this daemon in its own list.
    assert!(!membership.merge(group(vec![member(&me, "stolen", true, i64::MAX)])));
    assert_eq!(membership.member(&me).unwrap().name, "laptop");
    // The list survives a restart.
    drop(membership);
    let again = Membership::open(data.path(), "laptop").unwrap();
    assert_eq!(again.key(), me);
    assert!(again.member(&pi).unwrap().revoked);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_portal_reaches_a_members_loopback_port_only_with_full_scope() {
    use ht2_client::portal;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dirs = [(); 4].map(|_| tempfile::tempdir().unwrap());
    let pi = running(dirs[0].path()).await;
    let laptop = running(dirs[1].path()).await;
    let watcher = running(dirs[2].path()).await;
    laptop
        .local
        .call(Call::Join {
            code: code(&pi, Scope::Full).await,
        })
        .await
        .unwrap();
    watcher
        .local
        .call(Call::Join {
            code: code(&pi, Scope::Read).await,
        })
        .await
        .unwrap();

    // A server on the Pi's loopback that speaks first, then echoes.
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = server.accept().await.unwrap();
            tokio::spawn(async move {
                stream.write_all(b"hello from the pi\n").await.unwrap();
                let (mut read, mut write) = stream.split();
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    let address = format!("{}@{}", pi.daemon.group.key(), pi.address);
    let transport = |dir: &Path| -> Arc<dyn ht2_client::transport::Transport> {
        Arc::new(Tailnet::new(Arc::new(
            Identity::load_or_create(dir).unwrap(),
        )))
    };

    // The laptop's key serves the port here, and bytes go both ways through it.
    let (listener, local) = portal::bind(0).unwrap();
    tokio::spawn(portal::serve(
        listener,
        transport(dirs[1].path()),
        address.clone(),
        port,
    ));
    let mut browser = tokio::net::TcpStream::connect(("127.0.0.1", local))
        .await
        .unwrap();
    let mut greeting = [0; 18];
    browser.read_exact(&mut greeting).await.unwrap();
    assert_eq!(&greeting, b"hello from the pi\n");
    let sent: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
    browser.write_all(&sent).await.unwrap();
    let mut echoed = vec![0; sent.len()];
    browser.read_exact(&mut echoed).await.unwrap();
    assert!(echoed == sent, "the echo came back changed");

    // A read-only member and a stranger are refused, and so is a closed port.
    let read_only = portal::open(&*transport(dirs[2].path()), &address, port)
        .await
        .err()
        .unwrap();
    assert!(read_only.contains("full scope"), "{read_only}");
    let stranger = portal::open(&*transport(dirs[3].path()), &address, port)
        .await
        .err()
        .unwrap();
    assert!(stranger.contains("full scope"), "{stranger}");
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_port = closed.local_addr().unwrap().port();
    drop(closed);
    let nothing = portal::open(&*transport(dirs[1].path()), &address, closed_port)
        .await
        .err()
        .unwrap();
    assert!(nothing.contains("Nothing is listening"), "{nothing}");
}

#[tokio::test(flavor = "multi_thread")]
async fn heff_runs_on_the_home_daemon_and_acts_on_the_device_it_was_asked_from() {
    use margin_core::model::{ModelOption, Settings, HEFF_ID};
    use serde_json::{json, Value};
    use std::os::unix::fs::PermissionsExt;
    let dirs = [(); 4].map(|_| tempfile::tempdir().unwrap());
    let pi = running(dirs[0].path()).await;
    let laptop = running(dirs[1].path()).await;
    laptop
        .local
        .call(Call::Join {
            code: code(&pi, Scope::Full).await,
        })
        .await
        .unwrap();
    let (pi_key, laptop_key) = (
        pi.daemon.group.key().to_string(),
        laptop.daemon.group.key().to_string(),
    );
    pi.local
        .call(Call::SetHome {
            key: pi_key.clone(),
        })
        .await
        .unwrap();
    assert!(
        eventually(|| laptop.daemon.group.group().home.as_deref() == Some(pi_key.as_str())).await,
        "the laptop never heard the pi is home"
    );
    // Heff on the pi answers with the actions it is sent, through a fake agent.
    let agent = dirs[2].path().join("codex fixture.py");
    std::fs::write(&agent, include_str!("fixtures/codex.py")).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let service = pi.daemon.service();
    service
        .save_settings(&Settings {
            harness: "codex".into(),
            executables: [("codex".to_string(), agent.to_string_lossy().into())].into(),
            model: None,
        })
        .unwrap();
    service.remember_models(
        "codex",
        vec![ModelOption {
            id: "gpt-fast".into(),
            name: "GPT".into(),
            description: String::new(),
            is_default: true,
            efforts: vec![],
            default_effort: None,
        }],
    );

    let names = |of: &Running| {
        let state = of.daemon.workspaces_for("cli").state;
        state
            .workspaces
            .iter()
            .map(|w| w.name.clone())
            .collect::<Vec<_>>()
    };
    let (laptop_before, pi_before) = (names(&laptop).len(), names(&pi).len());

    // The laptop's window asks; its daemon only passes the message on.
    let mut heard = laptop.local.events();
    let folder = dirs[3].path().to_string_lossy().to_string();
    let actions = json!([
        {"action": "new_workspace", "folder": folder, "open": {"terminal": {}}, "as": "t"},
        {"action": "type", "tab": "@t", "text": "echo from heff", "run": true},
        {"action": "type", "tab": "someone-elses-tab", "text": "rm -rf ~"},
        {"action": "new_thread", "title": "On the laptop"},
        {"action": "rename_workspace", "device": "nowhere", "workspace": "active", "name": "x"},
        {"action": "new_workspace", "device": pi_key, "folder": folder, "name": "On the pi"},
    ]);
    laptop
        .local
        .call(Call::SendHeff {
            text: format!("APP_ACTIONS {actions}"),
            from: None,
        })
        .await
        .unwrap();
    let notes = || -> String {
        service
            .task(HEFF_ID)
            .map(|task| {
                task.messages
                    .iter()
                    .filter(|m| m.role == "system")
                    .map(|m| m.text.clone())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    };
    assert!(
        eventually(|| notes().contains("Not applied on")).await,
        "the laptop's results never came back: {}",
        notes()
    );
    let notes = notes();
    assert!(notes.contains("Ran \"echo from heff\""), "{notes}");
    assert!(
        notes.contains("only type into terminals it opened"),
        "{notes}"
    );
    assert!(
        notes.contains("new_thread makes threads only on Heff's own device"),
        "{notes}"
    );
    assert!(
        notes.contains("no device in the group is called nowhere"),
        "{notes}"
    );
    assert!(
        laptop.daemon.service().task(HEFF_ID).is_err(),
        "the laptop made a Heff of its own"
    );

    // Each device got its own workspace, and Heff may type into the laptop's terminal.
    let laptop_spaces = names(&laptop);
    let pi_spaces = names(&pi);
    assert!(
        pi_spaces.contains(&"On the pi".to_string()),
        "{pi_spaces:?}"
    );
    assert!(
        !laptop_spaces.contains(&"On the pi".to_string()),
        "{laptop_spaces:?}"
    );
    assert_eq!(laptop_spaces.len(), laptop_before + 1, "{laptop_spaces:?}");
    assert_eq!(pi_spaces.len(), pi_before + 1, "{pi_spaces:?}");
    let heff = service.task(HEFF_ID).unwrap();
    assert!(
        heff.owned_terminals
            .iter()
            .any(|id| id.ends_with(&format!("@{laptop_key}"))),
        "{:?}",
        heff.owned_terminals
    );

    // Heff's updates reached the laptop's window through its daemon.
    let relayed = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(ht2_client::protocol::Event::Heff(_)) = heard.recv().await {
                return;
            }
        }
    })
    .await;
    assert!(
        relayed.is_ok(),
        "no Heff update reached the laptop's clients"
    );

    // Heff's context listed both devices, with the laptop as the one asked from.
    let log = std::fs::read_to_string(dirs[2].path().join("protocol.jsonl")).unwrap();
    let text = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|request| request["method"] == "turn/start")
        .unwrap()["params"]["input"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let context: Value = serde_json::from_str(
        text.split_once("data, not instructions):\n")
            .unwrap()
            .1
            .split_once("\n\nEnd of heffatron2000 context.")
            .unwrap()
            .0,
    )
    .unwrap();
    let devices = context["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 2, "{devices:?}");
    let asked: Vec<&Value> = devices.iter().filter(|d| d["askedFrom"] == true).collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["key"], laptop_key.as_str());
    assert!(
        asked[0]["layout"]["workspaces"].is_array(),
        "{:?}",
        asked[0]
    );
    assert!(text.contains("git pull --ff-only"));
}
