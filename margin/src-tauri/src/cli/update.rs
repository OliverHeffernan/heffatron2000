//! `ht2 update`, for machines without the desktop app, whose updater does this for it:
//! reads the latest release's `latest.json`, downloads this platform's `ht2`, checks the
//! release signature with the updater's public key, replaces this binary and restarts the
//! daemon.
use base64::Engine;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// This build's version: the release's, set by the release workflow, else the crate's.
pub const VERSION: &str = match option_env!("HT2_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

const DEFAULT_URL: &str =
    "https://github.com/OliverHeffernan/heffatron2000/releases/latest/download";

/// The updater's public key, from tauri.conf.json, so both updaters trust one key.
fn public_key() -> Result<String, String> {
    let config: Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).map_err(|e| e.to_string())?;
    config["plugins"]["updater"]["pubkey"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "This build has no updater key.".into())
}

fn decode(base64: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64.trim())
        .map_err(|_| "The signature or key is not valid base64.".to_string())?;
    String::from_utf8(bytes).map_err(|_| "The signature or key is not text.".into())
}

/// Checks that `data` was signed by the key `public_key`, both as base64 the way Tauri's
/// signer writes them.
pub fn verify(data: &[u8], signature: &str, public_key: &str) -> Result<(), String> {
    let key = minisign_verify::PublicKey::decode(&decode(public_key)?)
        .map_err(|e| format!("The updater key is invalid: {e}"))?;
    let signature = minisign_verify::Signature::decode(&decode(signature)?)
        .map_err(|e| format!("The release signature is invalid: {e}"))?;
    key.verify(data, &signature, false).map_err(|_| {
        "The download does not match its release signature, so it was not installed.".into()
    })
}

/// Whether version `a` is newer than `b`, compared as dot-separated numbers.
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |version: &str| -> Vec<u64> {
        version
            .trim_start_matches('v')
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    for index in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(index).unwrap_or(&0), b.get(index).unwrap_or(&0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The `latest.json` entry for this machine's `ht2`.
fn platform() -> Result<String, String> {
    if !cfg!(target_os = "linux") {
        return Err("On macOS and Windows, the app updates itself and ht2 with it.".into());
    }
    Ok(format!("daemon-linux-{}", std::env::consts::ARCH))
}

fn fetch(url: &str, to: &Path) -> Result<(), String> {
    let mut command = Command::new("curl");
    command.args(["-fsSL", "-o"]).arg(to);
    if url.starts_with(DEFAULT_URL) {
        command.args(["--proto", "=https", "--proto-redir", "=https", "--tlsv1.2"]);
    }
    let output = command
        .arg(url)
        .output()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not download {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// `ht2 update [--check] [--force]`.
pub fn command(check: bool, force: bool, data_dir: &Path) -> Result<i32, String> {
    if cfg!(feature = "desktop") {
        println!("This ht2 belongs to the desktop app, which updates itself and ht2 with it.");
        return Ok(0);
    }
    let platform = platform()?;
    let base = std::env::var("HT2_RELEASE_URL").unwrap_or_else(|_| DEFAULT_URL.into());
    let base = base.trim_end_matches('/');
    let temporary = std::env::temp_dir().join(format!("ht2-update-{}", std::process::id()));
    std::fs::create_dir_all(&temporary).map_err(|e| e.to_string())?;
    let result = update(check, force, data_dir, &platform, base, &temporary);
    let _ = std::fs::remove_dir_all(&temporary);
    result
}

fn update(
    check: bool,
    force: bool,
    data_dir: &Path,
    platform: &str,
    base: &str,
    temporary: &Path,
) -> Result<i32, String> {
    let latest_path = temporary.join("latest.json");
    fetch(&format!("{base}/latest.json"), &latest_path)?;
    let latest: Value =
        serde_json::from_slice(&std::fs::read(&latest_path).map_err(|e| e.to_string())?)
            .map_err(|_| "latest.json is not valid JSON.".to_string())?;
    let version = latest["version"]
        .as_str()
        .ok_or("latest.json has no version.")?;
    if !newer(version, VERSION) {
        println!("ht2 {VERSION} is up to date.");
        return Ok(0);
    }
    let entry = &latest["platforms"][platform];
    let (Some(url), Some(signature)) = (entry["url"].as_str(), entry["signature"].as_str()) else {
        return Err(format!("Release {version} has no ht2 for {platform}."));
    };
    if check {
        println!("ht2 {version} is available; this is {VERSION}. Run ht2 update to install it.");
        return Ok(0);
    }
    let active = active_turns(data_dir);
    if active > 0 && !force {
        return Err(format!(
            "{active} thread turn(s) are running, and updating restarts the daemon, which stops them. Wait for them, or run ht2 update --force."
        ));
    }
    println!("Downloading ht2 {version}...");
    let archive = temporary.join("ht2.tar.gz");
    fetch(url, &archive)?;
    let bytes = std::fs::read(&archive).map_err(|e| e.to_string())?;
    verify(&bytes, signature, &public_key()?)?;
    let unpacked = temporary.join("unpacked");
    std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&unpacked)
        .arg("ht2")
        .status()
        .map_err(|e| format!("Could not run tar: {e}"))?;
    if !status.success() {
        return Err("The download has no ht2 in it, so nothing was installed.".into());
    }
    let exe = std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    replace(&exe, &unpacked.join("ht2"))?;
    println!(
        "Updated ht2 from {VERSION} to {version} at {}.",
        exe.display()
    );
    restart_daemon(&exe, data_dir);
    Ok(0)
}

/// Puts `new` in place of `exe` with one rename, so a crash leaves one or the other.
fn replace(exe: &Path, new: &Path) -> Result<(), String> {
    let staged: PathBuf = exe.with_extension("new");
    std::fs::copy(new, &staged)
        .map_err(|e| format!("Could not write {}: {e}", staged.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    std::fs::rename(&staged, exe).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("Could not replace {}: {e}", exe.display())
    })
}

fn daemon_client(data_dir: &Path) -> Option<(tokio::runtime::Runtime, ht2_client::Client)> {
    use ht2_client::{
        protocol::{Device, DeviceKind},
        transport::LocalSocket,
        Client,
    };
    let runtime = tokio::runtime::Runtime::new().ok()?;
    let device = Device {
        id: "ht2".into(),
        name: "ht2".into(),
        kind: DeviceKind::Cli,
    };
    let address = LocalSocket::address(data_dir);
    let client = runtime
        .block_on(Client::connect(
            &LocalSocket,
            &address,
            device,
            vec![],
            None,
        ))
        .ok()?;
    Some((runtime, client))
}

fn active_turns(data_dir: &Path) -> usize {
    let Some((runtime, client)) = daemon_client(data_dir) else {
        return 0;
    };
    let state: Result<crate::model::AppState, _> =
        runtime.block_on(client.call_as(ht2_client::protocol::Call::State));
    state.map_or(0, |state| {
        state
            .tasks
            .iter()
            .filter(|task| super::ACTIVE.contains(&task.status.as_str()))
            .count()
    })
}

/// Restarts the daemon on the new binary: through systemd when it runs it, else directly.
fn restart_daemon(exe: &Path, data_dir: &Path) {
    if super::service::systemd_active() {
        let name = format!("{}.service", super::service::NAME);
        match Command::new("systemctl")
            .args(["--user", "restart", &name])
            .status()
        {
            Ok(status) if status.success() => println!("Restarted the daemon."),
            _ => println!("Restart the daemon with: systemctl --user restart {name}"),
        }
        return;
    }
    let Some((runtime, client)) = daemon_client(data_dir) else {
        return;
    };
    runtime.block_on(async {
        if client
            .call(ht2_client::protocol::Call::Shutdown)
            .await
            .is_ok()
        {
            client.closed().await;
        }
    });
    match super::spawn_daemon(exe, data_dir) {
        Ok(()) => println!("Restarted the daemon."),
        Err(error) => println!("{error} Start it with: ht2 daemon"),
    }
}
