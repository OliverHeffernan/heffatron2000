//! Puts `ht2` on the user's PATH. On macOS and Linux it is a symlink to the app
//! binary in ~/.local/bin. On Windows it is a `.cmd` shim in
//! %LOCALAPPDATA%\heffatron2000\bin, which is added to the user's PATH.
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Installs the command for `exe`. With `replace` false (the app's own check at
/// startup) an existing command that still works is left alone, even if it
/// points at another build.
pub fn install(exe: &Path, replace: bool) -> Result<String, String> {
    if exe.to_string_lossy().contains("/AppTranslocation/") {
        return Err("macOS is running heffatron2000 from a temporary location. Move it to Applications, open it from there, then install ht2.".into());
    }
    let dir = bin_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let installed = place(exe, &dir, replace)?;
    // Git runs git-remote-ht2 for ht2:// remotes, such as the config's origin.
    helper(exe, &dir)?;
    let on_path = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|entry| entry == dir));
    Ok(match (installed, on_path) {
        (None, _) => format!("ht2 is already installed in {}.", dir.display()),
        (Some(path), true) => format!("Installed {}.", path.display()),
        (Some(path), false) => format!(
            "Installed {}. Add {} to your PATH to run it as ht2.",
            path.display(),
            dir.display()
        ),
    })
}

#[cfg(unix)]
fn bin_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("Could not find your home folder.")?;
    Ok(PathBuf::from(home).join(".local").join("bin"))
}

#[cfg(unix)]
fn place(exe: &Path, dir: &Path, replace: bool) -> Result<Option<PathBuf>, String> {
    let link = dir.join("ht2");
    if let Ok(metadata) = fs::symlink_metadata(&link) {
        if !metadata.file_type().is_symlink() {
            return Err(format!(
                "{} already exists and is not a symlink, so it was left alone.",
                link.display()
            ));
        }
        let current = fs::read_link(&link).map_err(|e| e.to_string())?;
        // fs::metadata follows the link, so it fails when the target is gone.
        if current == exe || (!replace && fs::metadata(&link).is_ok()) {
            return Ok(None);
        }
        fs::remove_file(&link).map_err(|e| e.to_string())?;
    }
    std::os::unix::fs::symlink(exe, &link).map_err(|e| e.to_string())?;
    Ok(Some(link))
}

#[cfg(unix)]
fn helper(exe: &Path, dir: &Path) -> Result<(), String> {
    let link = dir.join("git-remote-ht2");
    if fs::read_link(&link).ok().as_deref() == Some(exe) {
        return Ok(());
    }
    if fs::symlink_metadata(&link).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        fs::remove_file(&link).map_err(|e| e.to_string())?;
    }
    std::os::unix::fs::symlink(exe, &link).map_err(|e| e.to_string())
}

/// Git for Windows runs an extensionless script with a shebang through its own shell.
#[cfg(windows)]
fn helper(exe: &Path, dir: &Path) -> Result<(), String> {
    let exe = exe.to_string_lossy().replace('\\', "/");
    let body = format!("#!/bin/sh\nexec \"{exe}\" --cli git-remote-ht2 \"$@\"\n");
    fs::write(dir.join("git-remote-ht2"), body).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn bin_dir() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or("Could not find %LOCALAPPDATA%.")?;
    Ok(local.join("heffatron2000").join("bin"))
}

#[cfg(windows)]
fn place(exe: &Path, dir: &Path, replace: bool) -> Result<Option<PathBuf>, String> {
    use std::os::windows::process::CommandExt;
    let shim = dir.join("ht2.cmd");
    let body = format!(
        "@\"{}\" --cli %*\r\n@exit /b %ERRORLEVEL%\r\n",
        exe.display()
    );
    if let Ok(current) = fs::read_to_string(&shim) {
        let target = current
            .split('"')
            .nth(1)
            .map(Path::new)
            .is_some_and(Path::is_file);
        if current == body || (!replace && target) {
            return Ok(None);
        }
    }
    fs::write(&shim, body).map_err(|e| e.to_string())?;
    // Append to the user PATH (not the session's) unless it is already there.
    let script = "$d=$env:HT2_BIN; $p=[Environment]::GetEnvironmentVariable('Path','User'); \
        if (-not (($p -split ';') -contains $d)) { \
        [Environment]::SetEnvironmentVariable('Path', (@(([string]$p).TrimEnd(';'), $d) | Where-Object { $_ }) -join ';', 'User') }";
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("HT2_BIN", dir)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!(
            "Wrote {}, but could not add {} to your PATH.",
            shim.display(),
            dir.display()
        ));
    }
    Ok(Some(shim))
}
