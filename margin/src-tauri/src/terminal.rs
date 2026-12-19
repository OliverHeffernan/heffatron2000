//! Native host terminals, deliberately independent of the agent CLIs and their sandboxes.
use crate::{
    git,
    model::{id, TerminalEvent, TerminalScreen},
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

/// The environment variable that tells `ht2` which app terminal it runs in.
pub const TERMINAL_ENV: &str = "HT2_TERMINAL";

/// A folder holding an `ht2` that is this build, for the app's own terminals, so `ht2`
/// there reaches this app or daemon even beside an installed release.
pub fn app_bin(data_dir: &Path) -> Option<PathBuf> {
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()?;
    let bin = data_dir.join("bin");
    std::fs::create_dir_all(&bin).ok()?;
    // git-remote-ht2 is ht2 under the name Git runs for ht2:// remotes.
    #[cfg(unix)]
    for name in ["ht2", "git-remote-ht2"] {
        let link = bin.join(name);
        if std::fs::read_link(&link).ok().as_deref() != Some(exe.as_path()) {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&exe, &link).ok()?;
        }
    }
    #[cfg(windows)]
    for name in ["ht2.exe", "git-remote-ht2.exe"] {
        std::fs::copy(&exe, bin.join(name)).ok()?;
    }
    Some(bin)
}

pub struct Terminals {
    state: Mutex<(bool, HashMap<String, Arc<Session>>)>,
    emit: Arc<dyn Fn(TerminalEvent) + Send + Sync>,
    /// Where `ht2` in these terminals finds its app: (data folder, folder holding an `ht2`).
    app: Mutex<Option<(PathBuf, Option<PathBuf>)>>,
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
    /// What the output has drawn, so a client attaching later sees the same screen.
    screen: Mutex<Screen>,
    /// The size each viewing device shows the terminal at; the terminal takes the
    /// smallest, as tmux does, so it fits every one of them.
    viewers: Mutex<HashMap<String, (u16, u16)>>,
}
struct Screen {
    parser: vt100::Parser,
    /// Bytes of output so far.
    offset: u64,
}

/// A size `size` already checked is at least 1.
fn nonzero(value: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(value).unwrap_or(std::num::NonZeroU16::MIN)
}

/// Rows of scrollback kept per terminal, as many as a window's terminal keeps.
const SCROLLBACK: usize = 5000;

impl Screen {
    /// Bytes that redraw this screen in an empty terminal of its size: the scrollback
    /// and screen as lines, then the screen again with its cursor and input modes.
    fn replay(&self) -> Vec<u8> {
        let screen = self.parser.screen();
        let mut out = String::new();
        if screen.alternate_screen() {
            // A full-screen program: the shell's scrollback is underneath it.
            out.push_str("\x1b[?1049h");
        } else {
            let mut lines = String::new();
            let _ = screen.write_contents_formatted_basic(
                &mut lines,
                vt100::capture::BasicFormattedCaptureRange::Full(&mut Default::default()),
            );
            out.push_str(&lines.replace('\n', "\r\n"));
            out.push_str("\x1b[m");
        }
        out.push_str(&screen.state_formatted());
        out.into_bytes()
    }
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

/// Sends SIGHUP to every process still in session `sid`, which a terminal's shell leads.
#[cfg(unix)]
fn hang_up_session(sid: libc::pid_t) {
    #[cfg(target_os = "linux")]
    let pids: Vec<libc::pid_t> = std::fs::read_dir("/proc")
        .map(|dir| {
            dir.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    #[cfg(target_os = "macos")]
    let pids: Vec<libc::pid_t> = unsafe {
        let count = libc::proc_listallpids(std::ptr::null_mut(), 0).max(0) as usize;
        // Leave room for processes started between the two calls.
        let mut pids = vec![0 as libc::pid_t; count + 64];
        let bytes = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
        let found = libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes).max(0) as usize;
        pids.truncate(found);
        pids
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let pids: Vec<libc::pid_t> = Vec::new();
    for pid in pids {
        if pid > 0 && unsafe { libc::getsid(pid) } == sid {
            unsafe {
                libc::kill(pid, libc::SIGHUP);
            }
        }
    }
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
            // A killed or slow shell never forwards the hangup, and the kernel only signals
            // the foreground group, so hang up what is left of the shell's session directly.
            hang_up_session(pid as i32);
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
            app: Mutex::new(None),
        })
    }

    /// Makes `ht2` in new shells talk to this app: it reads `data_dir`, and `bin`, when
    /// given, goes first on PATH so its `ht2` is this build's.
    pub fn set_app(&self, data_dir: PathBuf, bin: Option<PathBuf>) {
        *self.app.lock().unwrap() = Some((data_dir, bin));
    }

    /// `root` is a validated task's worktree or a workspace folder the user chose; files
    /// opened in Neovim must be inside it.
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
        // `ht2` run in this terminal names it, so the app can turn the tab into a chat.
        let session_id = id();
        command.env(TERMINAL_ENV, &session_id);
        if let Some((data_dir, bin)) = self.app.lock().unwrap().clone() {
            command.env("HT2_DATA_DIR", data_dir);
            if let Some(bin) = bin {
                let rest = std::env::var_os("PATH").unwrap_or_default();
                let paths = std::iter::once(bin).chain(std::env::split_paths(&rest));
                if let Ok(path) = std::env::join_paths(paths) {
                    command.env("PATH", path);
                }
            }
        }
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
            screen: Mutex::new(Screen {
                parser: vt100::Parser::new(nonzero(rows), nonzero(cols), SCROLLBACK),
                offset: 0,
            }),
            viewers: Mutex::new(HashMap::new()),
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            #[cfg(not(unix))]
            killer: Mutex::new(child.clone_killer()),
            finished: AtomicBool::new(false),
            #[cfg(unix)]
            pid: child.process_id(),
            worker: Mutex::new(None),
        });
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
                        Ok(count) => {
                            // Sent while the screen is locked, so an attaching client gets
                            // each byte either in its screen or after it, never both.
                            let mut screen = output_session.screen.lock().unwrap();
                            screen.parser.process(&bytes[..count]);
                            let offset = screen.offset;
                            screen.offset += count as u64;
                            output_emit(TerminalEvent {
                                session_id: output_id.clone(),
                                offset,
                                data: bytes[..count].to_vec(),
                                exited: false,
                                exit_code: None,
                            });
                        }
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
            let offset = running.screen.lock().unwrap().offset;
            emit(TerminalEvent {
                session_id: event_id.clone(),
                offset,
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
    /// The shell's current folder, and whether a command runs in its foreground. A
    /// builtin such as `cd` never makes it busy. The folder is None where it cannot be read.
    pub fn state(&self, id: &str) -> Result<TerminalState, String> {
        let session = self.session(id)?;
        if session.finished.load(Ordering::Acquire) {
            return Err("Terminal has exited.".into());
        }
        #[cfg(unix)]
        {
            let pid = session.pid.ok_or("The shell's process is unknown.")?;
            let group = session
                .master
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|master| master.process_group_leader());
            let foreground = group
                .filter(|group| *group > 0)
                .map_or(pid, |group| group as u32);
            Ok(TerminalState {
                cwd: process_cwd(pid).map(|path| path.to_string_lossy().into_owned()),
                busy: foreground != pid,
                program: program_name(foreground).or_else(|| process_name(pid)),
            })
        }
        #[cfg(not(unix))]
        Ok(TerminalState {
            cwd: None,
            busy: false,
            program: None,
        })
    }
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let session = self.session(id)?;
        let master = session.master.lock().unwrap();
        master
            .as_ref()
            .ok_or("Terminal has exited.")?
            .resize(size(cols, rows)?)
            .map_err(|e| e.to_string())?;
        session
            .screen
            .lock()
            .unwrap()
            .parser
            .screen_mut()
            .set_size(nonzero(rows), nonzero(cols));
        Ok(())
    }

    /// `viewer` shows the terminal at this size; it takes the smallest any viewer shows.
    pub fn view(&self, id: &str, viewer: &str, cols: u16, rows: u16) -> Result<(), String> {
        size(cols, rows)?;
        let session = self.session(id)?;
        session
            .viewers
            .lock()
            .unwrap()
            .insert(viewer.into(), (cols, rows));
        self.fit(id, &session)
    }

    /// `viewer` no longer shows the terminal, or, without `id`, any terminal; the
    /// terminals keep running, sized for the viewers left.
    pub fn leave(&self, id: Option<&str>, viewer: &str) {
        let sessions: Vec<(String, Arc<Session>)> = {
            let state = self.state.lock().unwrap();
            state
                .1
                .iter()
                .filter(|(session, _)| id.is_none_or(|id| id == session.as_str()))
                .map(|(session, open)| (session.clone(), open.clone()))
                .collect()
        };
        for (session_id, session) in sessions {
            if session.viewers.lock().unwrap().remove(viewer).is_some() {
                let _ = self.fit(&session_id, &session);
            }
        }
    }

    fn fit(&self, id: &str, session: &Session) -> Result<(), String> {
        let smallest = {
            let viewers = session.viewers.lock().unwrap();
            let cols = viewers.values().map(|size| size.0).min();
            let rows = viewers.values().map(|size| size.1).min();
            cols.zip(rows)
        };
        let Some((cols, rows)) = smallest else {
            return Ok(());
        };
        if session.screen.lock().unwrap().parser.screen().size() == (nonzero(rows), nonzero(cols)) {
            return Ok(());
        }
        self.resize(id, cols, rows)
    }

    /// The terminal as it looks now, for a client attaching to it.
    pub fn screen(&self, id: &str) -> Result<TerminalScreen, String> {
        let session = self.session(id)?;
        let screen = session.screen.lock().unwrap();
        let (rows, cols) = screen.parser.screen().size();
        let (rows, cols) = (rows.get(), cols.get());
        Ok(TerminalScreen {
            data: screen.replay(),
            offset: screen.offset,
            cols,
            rows,
        })
    }

    /// Whether the session is open and its program still runs.
    pub fn alive(&self, id: &str) -> bool {
        self.session(id)
            .is_ok_and(|session| !session.finished.load(Ordering::Acquire))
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
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalState {
    pub cwd: Option<String>,
    pub busy: bool,
    /// The foreground program's name, such as zsh or nvim.
    pub program: Option<String>,
}

/// Interpreters whose scripts are often installed as commands, such as npm (a node
/// script) or pip (a python one).
#[cfg(unix)]
const INTERPRETERS: [&str; 8] = [
    "node", "python", "python3", "ruby", "perl", "bun", "deno", "php",
];

/// What a terminal's tab is named after: the process's name, or for an interpreter
/// running a command without an extension (`node /opt/homebrew/bin/npm`), that command.
/// `node server.js` stays node.
#[cfg(unix)]
pub fn program_name(pid: u32) -> Option<String> {
    let name = process_name(pid)?;
    // macOS framework builds call python "Python"; versioned builds "python3.12".
    let lower = name.to_lowercase();
    let interpreter = INTERPRETERS.contains(&lower.as_str()) || lower.starts_with("python3.");
    if !interpreter {
        return Some(name);
    }
    let script = process_args(pid)
        .and_then(|args| args.into_iter().skip(1).find(|arg| !arg.starts_with('-')))
        .and_then(|arg| {
            let file = Path::new(&arg).file_name()?.to_string_lossy().into_owned();
            (!file.contains('.') && !file.is_empty()).then_some(file)
        });
    Some(script.unwrap_or(name))
}

/// A process's arguments, its own name first.
#[cfg(target_os = "macos")]
fn process_args(pid: u32) -> Option<Vec<String>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    let mut size: libc::size_t = 0;
    let found = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if found != 0 || size < 4 {
        return None;
    }
    let mut buffer = vec![0u8; size];
    let read = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buffer.as_mut_ptr() as *mut libc::c_void,
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if read != 0 || size < 4 {
        return None;
    }
    buffer.truncate(size);
    // argc, then the executable's path, NUL padding, and argc NUL-terminated arguments.
    let argc = i32::from_ne_bytes(buffer[..4].try_into().ok()?) as usize;
    let rest = &buffer[4..];
    let start = rest.iter().position(|byte| *byte == 0)?;
    let args = rest[start..]
        .split(|byte| *byte == 0)
        .skip_while(|part| part.is_empty())
        .take(argc)
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect::<Vec<_>>();
    (!args.is_empty()).then_some(args)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_args(pid: u32) -> Option<Vec<String>> {
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args = raw
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect::<Vec<_>>();
    (!args.is_empty()).then_some(args)
}

/// A process's name, without the dash a login shell's name starts with.
#[cfg(unix)]
fn process_name(pid: u32) -> Option<String> {
    #[cfg(target_os = "macos")]
    let name = {
        let mut buffer = [0u8; 256];
        let length = unsafe {
            libc::proc_name(
                pid as libc::c_int,
                buffer.as_mut_ptr() as *mut libc::c_void,
                buffer.len() as u32,
            )
        };
        if length <= 0 {
            return None;
        }
        String::from_utf8_lossy(&buffer[..length as usize]).into_owned()
    };
    #[cfg(not(target_os = "macos"))]
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let name = name.trim().trim_start_matches('-');
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(target_os = "macos")]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    let read = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        )
    };
    if read != size {
        return None;
    }
    let bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(info.pvi_cdir.vip_path.as_ptr() as *const u8, 1024) };
    let end = bytes.iter().position(|byte| *byte == 0)?;
    (end > 0).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(&bytes[..end])))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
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
