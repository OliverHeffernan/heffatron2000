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

    let invitation = margin_core::group::Invitation::decode(&code(&a, Scope::Read).await).unwrap();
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
