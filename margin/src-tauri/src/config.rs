//! The Lua config as this computer evaluates it: [`ht2_config`] with this computer's
//! name, the agents this build knows, and Git lookups answered here.
use ht2_client::protocol::Capability;
pub use ht2_config::*;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// The daemon on this computer, with no screen of its own.
pub fn host() -> Host {
    host_as(Role::Daemon, &[Capability::Threads, Capability::Terminals])
}

/// This computer in `role`, able to do `capabilities`, which init.lua sees by their
/// protocol names, such as `heffatron.device.capabilities.browser`.
pub fn host_as(role: Role, capabilities: &[Capability]) -> Host {
    let capabilities = capabilities
        .iter()
        .filter_map(|capability| serde_json::to_value(capability).ok())
        .filter_map(|name| name.as_str().map(String::from))
        .collect();
    Host {
        device: DeviceInfo {
            name: computer_name(),
            role,
            os: std::env::consts::OS.into(),
            capabilities,
        },
        agents: crate::harness::all().map(|h| h.info().id).to_vec(),
        git: Arc::new(git),
    }
}

pub fn load(dir: &Path) -> Result<Config, String> {
    ht2_config::load(dir, &host())
}
pub fn read(dir: &Path) -> Loaded {
    ht2_config::read(dir, &host())
}
pub fn load_session(dir: &Path) -> Result<(Config, Session), String> {
    ht2_config::load_session(dir, &host())
}
pub fn read_session(dir: &Path) -> (Loaded, Option<Session>) {
    ht2_config::read_session(dir, &host())
}

/// Answers `heffatron.git` from this computer's repositories.
pub fn git(query: &GitQuery) -> Result<Value, String> {
    let base = query
        .base
        .as_ref()
        .map(PathBuf::from)
        .or_else(crate::paths::home)
        .unwrap_or_default();
    let path = crate::paths::expand(&query.folder, &base);
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    let repo = crate::git::project_root(&path)
        .map_err(|_| format!("{} is not in a Git repository", path.display()))?;
    let worktrees = crate::git::worktrees(&repo)?;
    if query.name == "worktrees" {
        return serde_json::to_value(worktrees).map_err(|e| e.to_string());
    }
    let current = crate::git::head_branch(&repo);
    let branches = crate::git::list_branches(&repo)?
        .into_iter()
        .map(|branch| {
            let local = branch.r#ref.strip_prefix("refs/heads/");
            let checkout = local.and_then(|name| {
                worktrees
                    .iter()
                    .find(|tree| tree.branch.as_deref() == Some(name))
                    .map(|tree| tree.path.clone())
            });
            serde_json::json!({
                "name": branch.name,
                "ref": branch.r#ref,
                "remote": local.is_none(),
                "current": current.as_deref() == Some(branch.r#ref.as_str()),
                "checkout": checkout,
            })
        })
        .collect();
    Ok(Value::Array(branches))
}

/// This computer's name, as other devices will show it.
pub fn computer_name() -> String {
    if let Some(name) = std::env::var("HT2_DEVICE_NAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
    {
        return name.trim().into();
    }
    #[cfg(unix)]
    {
        let mut buffer = [0u8; 256];
        if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } == 0 {
            let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
            let name = String::from_utf8_lossy(&buffer[..end]);
            // macOS reports "Olivers-MacBook.local".
            let name = name.strip_suffix(".local").unwrap_or(&name);
            if !name.is_empty() {
                return name.into();
            }
        }
    }
    #[cfg(windows)]
    if let Some(name) = std::env::var_os("COMPUTERNAME") {
        return name.to_string_lossy().into_owned();
    }
    "this computer".into()
}

/// Makes `dir` hold exactly `files`, a daemon's config folder, for a device with none of
/// its own. Writes only the files that changed, so the folder's watcher reruns init.lua
/// only when something did, and removes the ones the daemon no longer has.
pub fn mirror(dir: &Path, files: &ht2_client::protocol::ConfigFiles) -> std::io::Result<()> {
    use std::path::Component;
    let mut keep = std::collections::HashSet::new();
    for file in &files.files {
        let relative = Path::new(&file.path);
        // The daemon names files inside its folder; anything else stays out of this one.
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            continue;
        }
        let path = dir.join(relative);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(file.text.as_str()) {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, &file.text)?;
        }
        keep.insert(path);
    }
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path);
            } else if !keep.contains(&path) {
                std::fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}
