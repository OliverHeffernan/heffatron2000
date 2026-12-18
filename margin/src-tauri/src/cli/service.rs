//! Starts the daemon when the user logs in, so threads, terminals and scheduled jobs run
//! without the app: a systemd user service on Linux, which also runs from boot with no one
//! logged in once lingering is on; a LaunchAgent on macOS; a Run key on Windows.
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::process::Command;

/// The service's name: the systemd unit, the LaunchAgent label and the Run value.
pub const NAME: &str = "heffatron2000-daemon";

/// The systemd user unit that runs `exe` as the daemon for `data_dir`, with `path` as PATH,
/// so agent CLIs installed for the user are found.
pub fn systemd_unit(exe: &Path, data_dir: &Path, path: &str) -> String {
    let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    format!(
        "[Unit]\n\
         Description=heffatron2000 daemon: threads, terminals and scheduled jobs\n\
         After=network-online.target\n\
         \n\
         [Service]\n\
         ExecStart={} --cli daemon\n\
         Environment={}\n\
         Environment={}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        quote(&exe.to_string_lossy()),
        quote(&format!("HT2_DATA_DIR={}", data_dir.to_string_lossy())),
        quote(&format!("PATH={path}")),
    )
}

/// The LaunchAgent that runs `exe` as the daemon at login. It restarts after a crash but
/// not after `ht2 daemon stop`, which exits cleanly.
pub fn launch_agent(exe: &Path, data_dir: &Path, path: &str) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>dev.heffatron2000.daemon</string>
  <key>ProgramArguments</key>
  <array><string>{}</string><string>--cli</string><string>daemon</string></array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>HT2_DATA_DIR</key><string>{}</string>
    <key>PATH</key><string>{}</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>StandardErrorPath</key><string>{}</string>
</dict>
</plist>
"#,
        escape(&exe.to_string_lossy()),
        escape(&data_dir.to_string_lossy()),
        escape(path),
        escape(&data_dir.join("daemon.log").to_string_lossy()),
    )
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("Could not run {program}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(unix)]
fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "Could not find your home folder.".into())
}

/// Writes `body` to `path` unless it already holds it; answers whether it changed.
#[cfg(unix)]
fn write(path: &Path, body: &str) -> Result<bool, String> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == body) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, body).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Makes the daemon start at login, running `exe`, and starts it now if it is not running.
/// Answers what it did.
pub fn enable(exe: &Path, data_dir: &Path) -> Result<String, String> {
    let path = std::env::var("PATH").unwrap_or_default();
    #[cfg(target_os = "linux")]
    {
        let _ = &path;
        let unit = home()?
            .join(".config/systemd/user")
            .join(format!("{NAME}.service"));
        let changed = write(&unit, &systemd_unit(exe, data_dir, &path))?;
        run("systemctl", &["--user", "daemon-reload"]).map_err(|error| {
            format!("{error}\nThis system has no systemd user session, so ht2 cannot start the daemon at login. Start `ht2 daemon` from your own service manager or a startup script instead.")
        })?;
        run(
            "systemctl",
            &["--user", "enable", &format!("{NAME}.service")],
        )?;
        if changed {
            // A running daemon keeps serving; the unit takes over when it next starts.
            let _ = run(
                "systemctl",
                &["--user", "start", &format!("{NAME}.service")],
            );
        }
        let user = std::env::var("USER").unwrap_or_default();
        let linger = run("loginctl", &["enable-linger", &user]);
        return Ok(match linger {
            Ok(()) => format!(
                "The daemon starts at boot, before anyone logs in ({}).",
                unit.display()
            ),
            Err(error) => format!(
                "The daemon starts when you log in ({}). To start it at boot too, run: sudo loginctl enable-linger {user} ({error})",
                unit.display()
            ),
        });
    }
    #[cfg(target_os = "macos")]
    {
        let plist = home()?
            .join("Library/LaunchAgents")
            .join("dev.heffatron2000.daemon.plist");
        if write(&plist, &launch_agent(exe, data_dir, &path))? {
            let domain = format!("gui/{}", unsafe { libc::getuid() });
            let _ = run(
                "launchctl",
                &["bootout", &format!("{domain}/dev.heffatron2000.daemon")],
            );
            run(
                "launchctl",
                &["bootstrap", &domain, &plist.to_string_lossy()],
            )?;
        }
        return Ok(format!(
            "The daemon starts when you log in ({}).",
            plist.display()
        ));
    }
    #[cfg(windows)]
    {
        let _ = (&path, data_dir);
        let command = format!("\"{}\" --cli daemon", exe.display());
        run(
            "reg",
            &[
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                NAME,
                "/t",
                "REG_SZ",
                "/d",
                &command,
                "/f",
            ],
        )?;
        return Ok("The daemon starts when you log in.".into());
    }
    #[allow(unreachable_code)]
    Err("Starting the daemon at login is not supported on this system.".into())
}

/// Stops starting the daemon at login. A running daemon keeps running.
pub fn disable() -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let unit = home()?
            .join(".config/systemd/user")
            .join(format!("{NAME}.service"));
        let _ = run(
            "systemctl",
            &["--user", "disable", &format!("{NAME}.service")],
        );
        let _ = std::fs::remove_file(&unit);
        let _ = run("systemctl", &["--user", "daemon-reload"]);
    }
    #[cfg(target_os = "macos")]
    {
        let plist = home()?
            .join("Library/LaunchAgents")
            .join("dev.heffatron2000.daemon.plist");
        let _ = std::fs::remove_file(plist);
    }
    #[cfg(windows)]
    {
        let _ = run(
            "reg",
            &[
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                NAME,
                "/f",
            ],
        );
    }
    Ok("The daemon no longer starts at login. Stop the running one with ht2 daemon stop.".into())
}

/// Whether a systemd user service runs the daemon, so an update restarts it there.
pub fn systemd_active() -> bool {
    cfg!(target_os = "linux")
        && Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", &format!("{NAME}.service")])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}
