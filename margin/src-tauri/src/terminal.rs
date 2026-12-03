//! Native host terminals, deliberately independent of the agent CLIs and their sandboxes.
use crate::{
    git,
    model::{id, TerminalEvent},
};
#[cfg(not(unix))]
use portable_pty::ChildKiller;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub struct Terminals {
    state: Mutex<(bool, HashMap<String, Arc<Session>>)>,
    emit: Arc<dyn Fn(TerminalEvent) + Send + Sync>,
}
struct Session {
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    #[cfg(not(unix))]
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    #[cfg(unix)]
    pid: Option<u32>,
    finished: AtomicBool,
    worker: Mutex<Option<JoinHandle<()>>>,
}
fn size(cols: u16, rows: u16) -> Result<PtySize, String> {
    if cols == 0 || rows == 0 || cols > 1000 || rows > 1000 {
        return Err("Terminal dimensions must be between 1 and 1000.".into());
    }
    Ok(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })
}

/// The ordinary form of a Windows verbatim path, such as `C:\dir` for `\\?\C:\dir`,
/// which `fs::canonicalize` returns. cmd.exe cannot start in a verbatim path and falls
/// back to C:\Windows. Other paths are returned unchanged.
pub fn plain_path(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

// Accept an explicit search path so missing-editor tests never mutate process env.
pub fn find_nvim(path: Option<&std::ffi::OsStr>, cwd: &Path) -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    let fallbacks = ["/opt/homebrew/bin/nvim", "/usr/local/bin/nvim"];
    #[cfg(not(target_os = "macos"))]
    let fallbacks: [&str; 0] = [];
    which::which_in("nvim", path, cwd)
        .or_else(|error| {
            fallbacks
                .iter()
                .find_map(|candidate| which::which(candidate).ok())
                .ok_or(error)
        })
        .map_err(|_| "Neovim (nvim) was not found. Install Neovim and put nvim on PATH, or on macOS install it with `brew install neovim` (/opt/homebrew/bin or /usr/local/bin). Then reopen the file in heffatron2000.".into())
}

impl Session {
    fn stop(&self) {
        if self.finished.load(Ordering::Acquire) {
            return;
        }
        // Interactive jobs have their own foreground process group on Unix.
        #[cfg(unix)]
        if let Some(group) = self
            .master
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|m| m.process_group_leader())
        {
            if group > 0 && Some(group as u32) != self.pid {
                unsafe {
                    libc::kill(-group, libc::SIGKILL);
                }
            }
        }
        #[cfg(unix)]
        if let Some(pid) = self.pid {
            // Let interactive shells hang up their background jobs and reap them.
            unsafe {
                libc::kill(pid as i32, libc::SIGHUP);
            }
            let deadline = Instant::now() + Duration::from_millis(100);
            while !self.finished.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            // A shell can trap hangup; it must not prevent pane/app shutdown.
            if !self.finished.load(Ordering::Acquire) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGKILL);
                }
            }
        }
        #[cfg(not(unix))]
        let _ = self.killer.lock().unwrap().kill();
        self.master.lock().unwrap().take();
        self.writer.lock().unwrap().take();
    }
    fn join(&self) {
        if let Some(worker) = self.worker.lock().unwrap().take() {
            let _ = worker.join();
        }
    }
}
impl Terminals {
    pub fn new(emit: impl Fn(TerminalEvent) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new((false, HashMap::new())),
            emit: Arc::new(emit),
        })
    }

    /// Callers must resolve `root` from a validated task, never from arbitrary IPC paths.
    pub fn open(
        self: &Arc<Self>,
        root: &Path,
        cols: u16,
        rows: u16,
        path: Option<&str>,
        line: Option<u32>,
    ) -> Result<String, String> {
        if line == Some(0) {
            return Err("Editor line numbers start at 1.".into());
        }
        if path.is_none() && line.is_some() {
            return Err("A file path is required when opening an editor at a line.".into());
        }
        let mut command = if let Some(path) = path {
            let full = git::contained_file(root, path)?;
            let nvim = find_nvim(std::env::var_os("PATH").as_deref(), root)?;
            let mut command = CommandBuilder::new(nvim);
            if let Some(line) = line {
                command.arg(format!("+{line}"));
            }
            // Never interpolate a filename into shell commands or Ex commands.
            command.arg("--");
            command.arg(plain_path(&full));
            command
        } else {
            #[cfg(unix)]
            let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
            #[cfg(windows)]
            let shell = std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into());
            CommandBuilder::new(shell)
        };
        #[cfg(unix)]
        if path.is_none() {
            // A login shell, as Terminal.app and iTerm start: apps opened from Finder get a
            // bare PATH, and Homebrew and most installers extend it in ~/.zprofile.
            command.arg("-l");
            command.arg("-i");
        }
        command.cwd(plain_path(root));
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let mut state = self.state.lock().unwrap();
        if state.0 || state.1.len() >= 16 {
            return Err("Terminals are shutting down or the 16-session limit was reached.".into());
        }
        let pair = native_pty_system()
            .openpty(size(cols, rows)?)
            .map_err(|e| e.to_string())?;
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        // A nonblocking reader can stop even if a detached job keeps a slave fd open.
        #[cfg(unix)]
        if let Some(fd) = pair.master.as_raw_fd() {
            unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFL);
                if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
        }
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| {
                if path.is_some() {
                    format!("Could not launch Neovim: {e}. Check that nvim is executable and its runtime libraries are installed.")
                } else {
                    e.to_string()
                }
            })?;
        drop(pair.slave);
        let session = Arc::new(Session {
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            #[cfg(not(unix))]
            killer: Mutex::new(child.clone_killer()),
            finished: AtomicBool::new(false),
            #[cfg(unix)]
            pid: child.process_id(),
            worker: Mutex::new(None),
        });
        let session_id = id();
        state.1.insert(session_id.clone(), session.clone());
        let weak = Arc::downgrade(self);
        let emit = self.emit.clone();
        let event_id = session_id.clone();
        let running = session.clone();
        let worker = thread::spawn(move || {
            let output_session = running.clone();
            let output_id = event_id.clone();
            let output_emit = emit.clone();
            let output = thread::spawn(move || {
                let mut bytes = [0; 8192];
                let mut finished_at = None;
                loop {
                    if output_session.finished.load(Ordering::Acquire)
                        && finished_at.get_or_insert_with(Instant::now).elapsed()
                            > Duration::from_millis(100)
                    {
                        break; // A detached writer must not keep shutdown alive forever.
                    }
                    match reader.read(&mut bytes) {
                        Ok(0) => break,
                        Ok(count) => output_emit(TerminalEvent {
                            session_id: output_id.clone(),
                            data: bytes[..count].to_vec(),
                            exited: false,
                            exit_code: None,
                        }),
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            if output_session.finished.load(Ordering::Acquire) {
                                break;
                            }
                            thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => break, // Unix PTYs also report EIO at EOF.
                    }
                }
            });
            let status = child.wait().ok().map(|s| s.exit_code()); // Always reap the shell.
            running.finished.store(true, Ordering::Release);
            running.master.lock().unwrap().take();
            running.writer.lock().unwrap().take();
            let _ = output.join();
            emit(TerminalEvent {
                session_id: event_id.clone(),
                data: vec![],
                exited: true,
                exit_code: status,
            });
            if let Some(manager) = weak.upgrade() {
                manager.state.lock().unwrap().1.remove(&event_id);
            }
        });
        *session.worker.lock().unwrap() = Some(worker);
        Ok(session_id)
    }
    fn session(&self, id: &str) -> Result<Arc<Session>, String> {
        self.state
            .lock()
            .unwrap()
            .1
            .get(id)
            .cloned()
            .ok_or_else(|| "Unknown or exited terminal session.".into())
    }
    pub fn write(&self, id: &str, data: &str) -> Result<(), String> {
        if data.len() > 64 * 1024 {
            return Err("Terminal input exceeds 64 KiB.".into());
        }
        let session = self.session(id)?;
        let mut writer = session.writer.lock().unwrap();
        let writer = writer.as_mut().ok_or("Terminal has exited.")?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut remaining = data.as_bytes();
        while !remaining.is_empty() {
            if session.finished.load(Ordering::Acquire) || Instant::now() >= deadline {
                return Err("Terminal exited or stopped accepting input.".into());
            }
            match writer.write(remaining) {
                Ok(0) => return Err("Terminal input closed.".into()),
                Ok(count) => remaining = &remaining[count..],
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        writer.flush().map_err(|e| e.to_string())
    }
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let session = self.session(id)?;
        let master = session.master.lock().unwrap();
        master
            .as_ref()
            .ok_or("Terminal has exited.")?
            .resize(size(cols, rows)?)
            .map_err(|e| e.to_string())
    }
    pub fn close(&self, id: &str) -> Result<(), String> {
        // Idempotent so pane disposal may race the shell's natural exit.
        let session = self.state.lock().unwrap().1.remove(id);
        if let Some(session) = session {
            session.stop();
            session.join();
        }
        Ok(())
    }
    pub fn shutdown(&self) {
        let sessions = {
            let mut state = self.state.lock().unwrap();
            state.0 = true;
            std::mem::take(&mut state.1)
        };
        for session in sessions.values() {
            session.stop();
        }
        for session in sessions.values() {
            session.join();
        }
    }
}
impl Drop for Terminals {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    #[test]
    fn missing_nvim_has_actionable_error_without_changing_global_path() {
        let empty_path = tempfile::tempdir().unwrap();
        let error =
            super::find_nvim(Some(empty_path.path().as_os_str()), empty_path.path()).unwrap_err();
        assert!(error.contains("Neovim (nvim) was not found"));
        assert!(error.contains("Install Neovim"));
        assert!(error.contains("PATH"));
    }
}
