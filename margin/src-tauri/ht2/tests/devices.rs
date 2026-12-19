#![cfg(unix)]
//! `ht2` acting on other devices in the group: Git reaching another device's config
//! through `git-remote-ht2`, which is this `ht2` under another name, and `--device`.
//! These daemons listen on loopback.
use ht2_client::{
    protocol::{Call, Device, DeviceKind, PairingCode, Scope},
    transport::LocalSocket,
    Client,
};
use margin_core::daemon::Daemon;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::Arc,
};

struct Running {
    daemon: Arc<Daemon>,
    local: Client,
}

async fn running(data: &Path) -> Running {
    let socket = LocalSocket::address(data);
    let listener = LocalSocket::listen(&socket).await.unwrap();
    let daemon = Daemon::open(data.to_path_buf(), None).unwrap();
    tokio::spawn(daemon.clone().serve(listener));
    daemon.listen_on("127.0.0.1:0", None).await.unwrap();
    let device = Device {
        id: "cli".into(),
        name: "ht2".into(),
        kind: DeviceKind::Cli,
    };
    let local = Client::connect(&LocalSocket, &socket, device, vec![], None)
        .await
        .unwrap();
    Running { daemon, local }
}

async fn join(member: &Running, joining: &Running, scope: Scope) {
    let made: PairingCode = member
        .local
        .call_as(Call::PairingCode { scope })
        .await
        .unwrap();
    joining
        .local
        .call(Call::Join { code: made.code })
        .await
        .unwrap();
}

/// Runs `args` (ht2, or git with the helper on PATH) as the device whose data is `data`.
fn run(program: &str, args: &[&str], dir: &Path, data: &Path, home: &Path, bin: &Path) -> Output {
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .env("HOME", home)
        .env("HT2_DATA_DIR", data)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    output
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_clone_and_push_the_config_through_their_daemons_and_only_full_scope_pushes() {
    let dirs = [(); 6].map(|_| tempfile::tempdir().unwrap());
    let [pi_data, laptop_data, phone_data, laptop_home, phone_home, bin] =
        dirs.each_ref().map(|dir| dir.path().to_path_buf());
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_ht2"), bin.join("git-remote-ht2")).unwrap();

    // The Pi's config becomes a repository when its daemon follows it.
    let pi_config = pi_data.join("config");
    fs::create_dir_all(&pi_config).unwrap();
    fs::write(pi_config.join("init.lua"), "-- the pi's config\n").unwrap();
    let pi = running(&pi_data).await;
    pi.daemon.follow_config(pi_config.clone());
    let laptop = running(&laptop_data).await;
    let phone = running(&phone_data).await;
    join(&pi, &laptop, Scope::Full).await;
    join(&pi, &phone, Scope::Read).await;
    let pi_key = pi.daemon.group.key().to_string();

    // The laptop already has a starter config, which the clone replaces and keeps.
    let laptop_config = laptop_home.join(".config").join("heffatron2000");
    fs::create_dir_all(&laptop_config).unwrap();
    fs::write(laptop_config.join("init.lua"), "-- the laptop's own\n").unwrap();
    let ht2 = env!("CARGO_BIN_EXE_ht2");
    let cloned = run(
        ht2,
        &["config", "clone", &pi_key],
        &laptop_home,
        &laptop_data,
        &laptop_home,
        &bin,
    );
    assert!(cloned.status.success(), "{}", text(&cloned));
    assert_eq!(
        fs::read_to_string(laptop_config.join("init.lua")).unwrap(),
        "-- the pi's config\n"
    );
    let kept: Vec<PathBuf> = fs::read_dir(laptop_home.join(".config"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains("before-clone"))
        .collect();
    assert_eq!(kept.len(), 1, "the replaced config was not kept");
    assert_eq!(
        fs::read_to_string(kept[0].join("init.lua")).unwrap(),
        "-- the laptop's own\n"
    );

    // A push from the laptop updates the files on the Pi, so its daemon reloads them.
    fs::write(laptop_config.join("init.lua"), "-- changed on the laptop\n").unwrap();
    let git = |args: &[&str], dir: &Path, data: &Path, home: &Path| {
        run("git", args, dir, data, home, &bin)
    };
    for args in [
        &["commit", "-qam", "Change the config"][..],
        &["push", "-q", "origin", "HEAD"],
    ] {
        let done = git(args, &laptop_config, &laptop_data, &laptop_home);
        assert!(done.status.success(), "git {args:?}: {}", text(&done));
    }
    assert_eq!(
        fs::read_to_string(pi_config.join("init.lua")).unwrap(),
        "-- changed on the laptop\n"
    );

    // A read-only phone can fetch, but not push.
    let url = format!("ht2://{pi_key}/config");
    let phone_clone = phone_home.join("config");
    let fetched = git(
        &["clone", "-q", &url, "config"],
        &phone_home,
        &phone_data,
        &phone_home,
    );
    assert!(fetched.status.success(), "{}", text(&fetched));
    fs::write(phone_clone.join("init.lua"), "-- from the phone\n").unwrap();
    git(
        &["commit", "-qam", "Phone change"],
        &phone_clone,
        &phone_data,
        &phone_home,
    );
    let pushed = git(
        &["push", "-q", "origin", "HEAD"],
        &phone_clone,
        &phone_data,
        &phone_home,
    );
    assert!(!pushed.status.success());
    assert!(text(&pushed).contains("full scope"), "{}", text(&pushed));
    assert_eq!(
        fs::read_to_string(pi_config.join("init.lua")).unwrap(),
        "-- changed on the laptop\n"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn device_runs_workspace_commands_in_another_devices_workspaces() {
    let dirs = [(); 4].map(|_| tempfile::tempdir().unwrap());
    let [pi_data, laptop_data, home, folder] = dirs.each_ref().map(|dir| dir.path().to_path_buf());
    let pi = running(&pi_data).await;
    let laptop = running(&laptop_data).await;
    join(&pi, &laptop, Scope::Full).await;
    let pi_key = pi.daemon.group.key().to_string();
    let names = |of: &Running| -> Vec<String> {
        let state = of.daemon.workspaces_for("cli").state;
        state.workspaces.iter().map(|w| w.name.clone()).collect()
    };

    let ht2 = env!("CARGO_BIN_EXE_ht2");
    let folder = folder.to_string_lossy().to_string();
    let args = [
        "workspace",
        "new",
        &folder,
        "--name",
        "From the laptop",
        "--device",
        &pi_key,
    ];
    let made = run(ht2, &args, &home, &laptop_data, &home, &home);
    assert!(made.status.success(), "{}", text(&made));
    assert!(names(&pi).contains(&"From the laptop".to_string()));
    assert!(!names(&laptop).contains(&"From the laptop".to_string()));

    let listed = run(
        ht2,
        &["workspace", "ls", "--device", &pi_key],
        &home,
        &laptop_data,
        &home,
        &home,
    );
    assert!(listed.status.success(), "{}", text(&listed));
    assert!(
        text(&listed).contains("From the laptop"),
        "{}",
        text(&listed)
    );
}
