//! Locating and launching CLI processes so they can be stopped as a group.
use std::{ffi::OsString, path::PathBuf};
use tokio::process::Command;

/// GUI applications on macOS do not inherit a login shell's PATH.
fn search_path() -> Option<OsString> {
    let mut paths: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    paths.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        paths.extend([
            home.join(".local/bin"),
            home.join(".cargo/bin"),
            home.join(".npm-global/bin"),
            home.join(".claude/local"),
            home.join("AppData/Roaming/npm"),
        ]);
    }
    std::env::join_paths(paths).ok()
}

pub fn executable(name: &str) -> Result<PathBuf, String> {
    which::which_in(
        name,
        search_path(),
        std::env::current_dir().map_err(|e| e.to_string())?,
    )
    .map_err(|_| {
        format!("{name} was not found. Install it, or set the full executable path in Settings.")
    })
}

/// A command for `path` that is killed with the app. `npm_entry` is the file an
/// official npm `.cmd` shim launches, relative to the shim's directory; a `.js`
/// entry runs with Node. Other `.cmd`/`.bat` wrappers are refused so user text is
/// never passed through `cmd /C`.
pub fn command(path: &str, npm_entry: &str) -> Result<Command, String> {
    let executable = executable(path)?;
    let mut command = if executable
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        let entry = executable.parent().unwrap().join(npm_entry);
        if !entry.is_file() {
            return Err("Select the CLI's executable or its official npm shim; arbitrary .cmd/.bat wrappers are not supported.".into());
        }
        if entry.extension().is_some_and(|e| e == "js") {
            let mut command = Command::new(self::executable("node")?);
            command.arg(entry);
            command
        } else {
            Command::new(entry)
        }
    } else {
        Command::new(executable)
    };
    if let Some(path) = search_path() {
        command.env("PATH", path);
    }
    command.kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    Ok(command)
}

/// Stops the process and everything it started.
pub async fn kill_tree(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x08000000)
            .output()
            .await;
    }
}

/// Best-effort synchronous variant for `Drop`.
pub fn signal_tree(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), libc::SIGTERM);
    }
    // Not waited for: Drop must not block. Without this, an agent dropped without being
    // closed left its process tree running, since killing the launcher stops only it.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x08000000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}
