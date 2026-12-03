//! What the sidebar's thread rows show and do beyond the thread itself: project
//! icons, the hover card's Git and pull request details, and opening a worktree
//! in the file manager or a terminal.
use crate::{git, model::Task};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ICON_LIMIT: u64 = 2 * 1024 * 1024;

/// A project's ID: the same for every thread in that project, whatever its checkout.
pub fn project_id(repo_path: &str) -> String {
    let hash = Sha256::digest(repo_path.as_bytes());
    hash.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

fn icon_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("project-icons")
}

fn mime(extension: &str) -> Option<&'static str> {
    match extension {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

/// Copies an image into the app's data folder as the project's icon. ICNS files are
/// converted to PNG on macOS, since web views cannot show them.
pub fn set_project_icon(data_dir: &Path, repo_path: &str, source: &Path) -> Result<(), String> {
    if repo_path.is_empty() {
        return Err("Threads without a project have no project icon.".into());
    }
    let extension = source
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let size = fs::metadata(source).map_err(|e| e.to_string())?.len();
    if size > ICON_LIMIT {
        return Err("Choose an icon image of 2 MB or less.".into());
    }
    let dir = icon_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let id = project_id(repo_path);
    let (target, extension) = if extension == "icns" {
        (dir.join(format!("{id}.png.tmp")), "png")
    } else if mime(&extension).is_some() {
        (
            dir.join(format!("{id}.{extension}.tmp")),
            extension.as_str(),
        )
    } else {
        return Err("Choose a PNG, JPEG, SVG or ICNS image.".into());
    };
    if source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("icns"))
    {
        convert_icns(source, &target)?;
    } else {
        fs::copy(source, &target).map_err(|e| e.to_string())?;
    }
    reset_project_icon(data_dir, repo_path)?;
    fs::rename(&target, dir.join(format!("{id}.{extension}"))).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn convert_icns(source: &Path, target: &Path) -> Result<(), String> {
    let status = Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z", "256"])
        .arg(source)
        .arg("--out")
        .arg(target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not read that ICNS file.".into())
    }
}

#[cfg(not(target_os = "macos"))]
fn convert_icns(_: &Path, _: &Path) -> Result<(), String> {
    Err("ICNS icons are only supported on macOS. Choose a PNG, JPEG or SVG image.".into())
}

/// Removes the project's icon, so its threads show its initials again.
pub fn reset_project_icon(data_dir: &Path, repo_path: &str) -> Result<(), String> {
    let id = project_id(repo_path);
    let Ok(entries) = fs::read_dir(icon_dir(data_dir)) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".tmp") && name.split('.').next() == Some(id.as_str()) {
            fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Every project icon as a data URL, by project ID.
pub fn project_icons(data_dir: &Path) -> HashMap<String, String> {
    let mut icons = HashMap::new();
    let Ok(entries) = fs::read_dir(icon_dir(data_dir)) else {
        return icons;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let (Some(id), Some(mime)) = (
            path.file_stem().and_then(|s| s.to_str()),
            path.extension().and_then(|e| e.to_str()).and_then(mime),
        ) else {
            continue;
        };
        if let Ok(bytes) = fs::read(&path) {
            icons.insert(
                id.to_string(),
                format!("data:{mime};base64,{}", BASE64.encode(bytes)),
            );
        }
    }
    icons
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub state: String,
    pub url: String,
    /// "passing", "failing", "pending" or None when there are no checks.
    pub checks: Option<String>,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ThreadDetails {
    /// Commits on the branch that its upstream lacks, and the reverse; None without an upstream.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub upstream: Option<String>,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub pull_request: Option<PullRequest>,
    /// Why Git details are missing, such as an archived thread's removed worktree.
    pub error: Option<String>,
}

/// The Git state of the thread's checkout, and its branch's pull request if `gh` knows one.
pub fn thread_details(task: &Task) -> ThreadDetails {
    let mut details = ThreadDetails::default();
    if task.repo_path.is_empty() {
        return details;
    }
    let root = Path::new(&task.worktree_path);
    if !root.is_dir() {
        details.error = Some("The worktree is not on disk.".into());
        return details;
    }
    match git::text(root, &["status", "--porcelain=v1"]) {
        Ok(status) => {
            for line in status.lines() {
                let bytes = line.as_bytes();
                if line.starts_with("??") {
                    details.untracked += 1;
                    continue;
                }
                if bytes.first().is_some_and(|c| *c != b' ') {
                    details.staged += 1;
                }
                if bytes.get(1).is_some_and(|c| *c != b' ') {
                    details.unstaged += 1;
                }
            }
        }
        Err(error) => {
            details.error = Some(error);
            return details;
        }
    }
    if let Ok(upstream) = git::text(
        root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    ) {
        if let Ok(counts) = git::text(
            root,
            &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
        ) {
            let mut parts = counts.split_whitespace().map(|n| n.parse().ok());
            details.ahead = parts.next().flatten();
            details.behind = parts.next().flatten();
        }
        details.upstream = Some(upstream);
    }
    details.pull_request = pull_request(root);
    details
}

/// The branch's pull request from the GitHub CLI, or None without `gh`, a remote or a PR.
fn pull_request(root: &Path) -> Option<PullRequest> {
    let gh = crate::harness::executable("gh").ok()?;
    let mut child = Command::new(gh)
        .current_dir(root)
        .args(["pr", "view", "--json", "number,state,url,statusCheckRollup"])
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait().ok()? {
            Some(status) if status.success() => break,
            Some(_) => return None,
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let output = child.wait_with_output().ok()?;
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    Some(PullRequest {
        number: value["number"].as_u64()?,
        state: value["state"].as_str().unwrap_or_default().to_string(),
        url: value["url"].as_str().unwrap_or_default().to_string(),
        checks: check_summary(&value["statusCheckRollup"]),
    })
}

/// One word for a pull request's checks: failing beats pending beats passing.
pub fn check_summary(rollup: &serde_json::Value) -> Option<String> {
    let checks = rollup.as_array().filter(|c| !c.is_empty())?;
    let outcome = |check: &serde_json::Value| {
        // Check runs have status and conclusion; commit statuses have state.
        let conclusion = check["conclusion"]
            .as_str()
            .or_else(|| check["state"].as_str())
            .unwrap_or_default()
            .to_ascii_uppercase();
        let status = check["status"].as_str().unwrap_or("COMPLETED");
        match conclusion.as_str() {
            "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED"
            | "STARTUP_FAILURE" => 2,
            _ if status != "COMPLETED" || conclusion == "PENDING" || conclusion == "EXPECTED" => 1,
            _ => 0,
        }
    };
    Some(
        match checks.iter().map(outcome).max().unwrap_or(0) {
            2 => "failing",
            1 => "pending",
            _ => "passing",
        }
        .into(),
    )
}

/// Shows the folder in Finder, Explorer or the desktop's file manager.
pub fn reveal(path: &Path) -> Result<(), String> {
    if !path.is_dir() {
        return Err("This thread's worktree is not on disk.".into());
    }
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");
    #[cfg(windows)]
    let mut command = Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = Command::new("xdg-open");
    spawn(command.arg(path))
}

fn spawn(command: &mut Command) -> Result<(), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open it: {e}"))
}

/// Opens the folder in the user's terminal app: on macOS the app set to open shell
/// scripts, else Terminal; `$TERMINAL` or `x-terminal-emulator` on Linux; Windows
/// Terminal, else Command Prompt, on Windows.
pub fn open_terminal(path: &Path) -> Result<(), String> {
    if !path.is_dir() {
        return Err("This thread's worktree is not on disk.".into());
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("/usr/bin/open");
        match default_terminal() {
            Some(bundle) => command.args(["-b", &bundle]),
            None => command.args(["-a", "Terminal"]),
        };
        spawn(command.arg(path))
    }
    #[cfg(windows)]
    {
        if spawn(Command::new("wt").arg("-d").arg(path)).is_ok() {
            return Ok(());
        }
        spawn(
            Command::new("cmd")
                .args(["/c", "start", "cmd", "/k", "cd", "/d"])
                .arg(path),
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let terminal = std::env::var("TERMINAL")
            .ok()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "x-terminal-emulator".into());
        spawn(Command::new(terminal).current_dir(path))
    }
}

/// The bundle ID of the app LaunchServices opens shell scripts with, if the user chose one.
#[cfg(target_os = "macos")]
fn default_terminal() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let plist = Path::new(&home)
        .join("Library/Preferences/com.apple.LaunchServices/com.apple.launchservices.secure.plist");
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(plist)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    terminal_handler(&value)
}

/// Picks the shell-script handler from LaunchServices' handler list.
pub fn terminal_handler(launch_services: &serde_json::Value) -> Option<String> {
    let handlers = launch_services["LSHandlers"].as_array()?;
    ["com.apple.terminal.shell-script", "public.unix-executable"]
        .iter()
        .find_map(|kind| {
            handlers
                .iter()
                .find(|h| h["LSHandlerContentType"] == *kind)
                .and_then(|h| {
                    h["LSHandlerRoleAll"]
                        .as_str()
                        .or(h["LSHandlerRoleShell"].as_str())
                })
                .filter(|bundle| !bundle.is_empty() && *bundle != "-")
                .map(String::from)
        })
}
