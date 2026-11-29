//! `ht2`, the heffatron2000 command. It is the app binary run under the name
//! `ht2` (or with `--cli`). Commands that only read history open the database
//! read-only and work while the app is closed; commands that change something
//! ask the running app over [`ipc`], starting it first if needed.
pub mod install;
pub mod ipc;

use crate::{config, git, harness, model::Task, store::Store};
use ipc::Request;
use serde_json::{json, Value};
use std::{
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const IDENTIFIER: &str = "dev.heffatron2000.desktop";
const ACTIVE: [&str; 4] = ["running", "reviewing", "asking", "needsApproval"];

const HELP: &str = "ht2 — heffatron2000 from the terminal

Usage:
  ht2                     Open the new-task popup for this folder's project
  ht2 PROMPT…             Start a task here right away, without focusing the app
  ht2 -                   Start a task with the prompt read from stdin
  … | ht2                 Open the popup with stdin as the prompt
  ht2 new PROMPT…         The same, for prompts that start with a command name

  ht2 ls                  List threads (--archived, --all, --json)
  ht2 status              Threads for this folder's project (--json)
  ht2 open [FILE[:LINE]]  Show the thread for this folder, optionally with FILE in Neovim
  ht2 cd [THREAD]         Print a thread's worktree path: cd \"$(ht2 cd)\"
  ht2 brief [THREAD]      Print the latest change brief as Markdown
  ht2 diff [THREAD]       Print the latest saved patch
  ht2 wait [THREAD]       Wait for a thread's turn to finish; non-zero if it failed
  ht2 archive [THREAD]    Archive a thread (unarchive restores it)
  ht2 config [--path]     Edit init.lua in $VISUAL or $EDITOR
  ht2 doctor              Check git, Neovim, the agent CLIs and the app
  ht2 install             Put ht2 on your PATH for this build of the app

Starting a task (by default it works in the current checkout, on its branch):
  -p, --project PATH      Project folder (default: the current folder's Git root)
      --no-project        Use a private scratch folder instead of a project
      --new-worktree      Give the task its own new worktree instead of the current checkout
  -b, --branch NAME       Start a new worktree from this local or remote-tracking branch
      --reuse             With --branch, work in that branch's existing checkout
  -a, --agent ID          Agent CLI, such as codex or claude
  -m, --model NAME        Model for this thread
  -w, --wait              Wait for the turn to finish

THREAD is an ID prefix or part of a title. Without one, ht2 uses the thread whose
worktree contains the current folder, or the newest thread in this project.";

/// The arguments when this process was started as the CLI rather than the app.
pub fn invocation() -> Option<Vec<String>> {
    let mut args = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned());
    let program = args.next()?;
    let rest: Vec<String> = args.collect();
    let name = Path::new(&program).file_stem()?.to_string_lossy();
    if name.eq_ignore_ascii_case("ht2") {
        Some(rest)
    } else if rest.first().is_some_and(|arg| arg == "--cli") {
        Some(rest[1..].to_vec())
    } else {
        None
    }
}

/// Runs the CLI and returns its exit code.
pub fn main(args: Vec<String>) -> i32 {
    // Rust ignores SIGPIPE, so `ht2 ls | head` would panic instead of stopping quietly.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    match run(args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("ht2: {error}");
            1
        }
    }
}

/// The app's data folder, where Tauri keeps it for the app's identifier.
pub fn data_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("HT2_DATA_DIR") {
        return Ok(dir.into());
    }
    #[cfg(target_os = "macos")]
    let base = home()?.join("Library").join("Application Support");
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("APPDATA").ok_or("Could not find %APPDATA%.")?);
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .map_or_else(|| home().map(|home| home.join(".local").join("share")), Ok)?;
    Ok(base.join(IDENTIFIER))
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| "Could not find your home folder.".into())
}

fn config_dir() -> Result<PathBuf, String> {
    Ok(home()?.join(".config").join("heffatron2000"))
}

/// Parsed flags and positional arguments for one command.
struct Args {
    positional: Vec<String>,
    flags: Vec<(&'static str, Option<String>)>,
}
impl Args {
    /// `spec` lists (long name, short letter, takes a value).
    fn parse(args: &[String], spec: &[(&'static str, Option<char>, bool)]) -> Result<Self, String> {
        let mut parsed = Args {
            positional: vec![],
            flags: vec![],
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                parsed.positional.extend(args.by_ref().cloned());
                break;
            }
            let (name, inline) = if let Some(long) = arg.strip_prefix("--") {
                let (name, value) = long
                    .split_once('=')
                    .map_or((long, None), |(name, value)| (name, Some(value.to_owned())));
                let found = spec.iter().find(|(long, _, _)| *long == name);
                (
                    found.ok_or_else(|| format!("Unknown option --{name}. See ht2 help."))?,
                    value,
                )
            } else if arg.len() == 2 && arg.starts_with('-') && arg != "-" {
                let letter = arg.chars().nth(1);
                let found = spec.iter().find(|(_, short, _)| *short == letter);
                (
                    found.ok_or_else(|| format!("Unknown option {arg}. See ht2 help."))?,
                    None,
                )
            } else {
                parsed.positional.push(arg.clone());
                continue;
            };
            let (long, _, takes_value) = *name;
            let value = if takes_value {
                Some(match inline {
                    Some(value) => value,
                    None => args
                        .next()
                        .cloned()
                        .ok_or_else(|| format!("--{long} needs a value."))?,
                })
            } else if inline.is_some() {
                return Err(format!("--{long} does not take a value."));
            } else {
                None
            };
            parsed.flags.push((long, value));
        }
        Ok(parsed)
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(flag, _)| *flag == name)
    }
    fn value(&self, name: &str) -> Option<String> {
        self.flags
            .iter()
            .rev()
            .find(|(flag, _)| *flag == name)
            .and_then(|(_, value)| value.clone())
    }
    /// At most one positional argument.
    fn single(&self) -> Result<Option<&str>, String> {
        match self.positional.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one)),
            _ => Err("Too many arguments. See ht2 help.".into()),
        }
    }
}

fn run(args: Vec<String>) -> Result<i32, String> {
    let (command, rest) = match args.first().map(String::as_str) {
        Some(
            command @ ("new" | "ls" | "list" | "status" | "open" | "cd" | "brief" | "diff" | "wait"
            | "archive" | "unarchive" | "config" | "doctor" | "install" | "help"
            | "version"),
        ) => (command, &args[1..]),
        Some("-h" | "--help") => ("help", &args[1..]),
        Some("-V" | "--version") => ("version", &args[1..]),
        _ => ("new", &args[..]),
    };
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let thread = [("json", None, false)];
    match command {
        "help" => {
            println!("{HELP}");
            Ok(0)
        }
        "version" => {
            println!("ht2 {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        "new" => new(rest, &cwd),
        "ls" | "list" => {
            let args = Args::parse(
                rest,
                &[
                    ("archived", None, false),
                    ("all", None, false),
                    ("json", None, false),
                ],
            )?;
            args.single()?
                .map_or(Ok(()), |_| Err("ls takes no arguments."))?;
            let tasks: Vec<Task> = history()?
                .into_iter()
                .filter(|task| task.parent_id.is_none())
                .filter(|task| args.has("all") || task.archived == args.has("archived"))
                .collect();
            print_threads(&tasks, args.has("json"));
            Ok(0)
        }
        "status" => {
            let args = Args::parse(rest, &thread)?;
            args.single()?
                .map_or(Ok(()), |_| Err("status takes no arguments."))?;
            let tasks = history()?;
            let project = project_of(&tasks, &cwd)?;
            let here: Vec<Task> = tasks
                .into_iter()
                .filter(|task| task.parent_id.is_none() && !task.archived)
                .filter(|task| !task.repo_path.is_empty() && canonical(&task.repo_path) == project)
                .collect();
            if !args.has("json") {
                println!("{}", project.display());
            }
            print_threads(&here, args.has("json"));
            Ok(0)
        }
        "cd" => {
            let args = Args::parse(rest, &[])?;
            let tasks = history()?;
            println!(
                "{}",
                select_thread(&tasks, args.single()?, &cwd)?.worktree_path
            );
            Ok(0)
        }
        "brief" | "diff" => {
            let args = Args::parse(rest, &[])?;
            let tasks = history()?;
            let task = select_thread(&tasks, args.single()?, &cwd)?;
            let Some(snapshot) = task.snapshots.last() else {
                return Err(format!("\"{}\" has no saved change yet.", task.title));
            };
            if command == "diff" {
                print!("{}", snapshot.diff);
            } else {
                print!("{}", brief(task));
            }
            Ok(0)
        }
        "wait" => {
            let args = Args::parse(rest, &[])?;
            let tasks = history()?;
            wait(&select_thread(&tasks, args.single()?, &cwd)?.id)
        }
        "archive" | "unarchive" => {
            let args = Args::parse(rest, &[])?;
            let tasks = history()?;
            let task = select_thread(&tasks, args.single()?, &cwd)?;
            let archived = command == "archive";
            let task = send(
                Request::Archive {
                    task_id: task.id.clone(),
                    archived,
                },
                true,
            )?;
            println!(
                "{} {}",
                if archived { "Archived" } else { "Restored" },
                task["title"].as_str().unwrap_or_default()
            );
            Ok(0)
        }
        "open" => {
            let args = Args::parse(rest, &[("thread", Some('t'), true)])?;
            open(args.single()?, args.value("thread").as_deref(), &cwd)
        }
        "config" => {
            let args = Args::parse(rest, &[("path", None, false)])?;
            let dir = config_dir()?;
            config::ensure(&dir, "")?;
            let file = dir.join("init.lua");
            if args.has("path") {
                println!("{}", file.display());
                return Ok(0);
            }
            edit(&file)
        }
        "doctor" => doctor(),
        "install" => {
            let exe = std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            println!("{}", install::install(&exe, true)?);
            Ok(0)
        }
        _ => unreachable!(),
    }
}

fn new(rest: &[String], cwd: &Path) -> Result<i32, String> {
    let args = Args::parse(
        rest,
        &[
            ("project", Some('p'), true),
            ("no-project", None, false),
            ("new-worktree", None, false),
            ("branch", Some('b'), true),
            ("reuse", None, false),
            ("agent", Some('a'), true),
            ("model", Some('m'), true),
            ("wait", Some('w'), false),
        ],
    )?;
    let folder = match args.value("project") {
        Some(path) => cwd.join(path),
        None => cwd.to_path_buf(),
    };
    if args.has("no-project")
        && ["project", "branch", "reuse", "new-worktree"]
            .iter()
            .any(|flag| args.has(flag))
    {
        return Err(
            "--no-project cannot be combined with --project, --branch, --reuse or --new-worktree."
                .into(),
        );
    }
    if args.has("reuse") && args.has("new-worktree") {
        return Err("--reuse and --new-worktree cannot be combined.".into());
    }
    // The popup preselects the current checkout unless asked for a new worktree.
    let popup_branch = || {
        (!args.has("no-project") && !args.has("new-worktree"))
            .then(|| current_branch(&folder))
            .flatten()
    };
    let mut prompt = args.positional.join(" ");
    let from_stdin = prompt == "-";
    if from_stdin || (prompt.is_empty() && !std::io::stdin().is_terminal()) {
        prompt.clear();
        std::io::stdin()
            .read_to_string(&mut prompt)
            .map_err(|e| format!("Could not read the prompt from stdin: {e}"))?;
    }
    if prompt.trim().is_empty() && !from_stdin {
        if ["branch", "reuse", "agent", "model", "wait"]
            .iter()
            .any(|flag| args.has(flag))
        {
            return Err("--branch, --reuse, --agent, --model and --wait need a prompt. Without one, ht2 opens the popup.".into());
        }
        let project = if args.has("no-project") {
            String::new()
        } else {
            // Outside a repository the popup shows why the folder cannot be used.
            git::project_root(&folder)
                .or_else(|_| std::fs::canonicalize(&folder).map_err(|e| e.to_string()))?
                .to_string_lossy()
                .into()
        };
        send(
            Request::NewPrompt {
                project: Some(project),
                prompt: String::new(),
                branch: popup_branch(),
            },
            false,
        )?;
        return Ok(0);
    }
    if prompt.trim().is_empty() {
        return Err("The prompt from stdin is empty.".into());
    }
    if args.positional.is_empty() && !from_stdin {
        // Piped text without a prompt argument fills in the popup for review.
        let project = (!args.has("no-project"))
            .then(|| git::project_root(&folder).ok())
            .flatten()
            .map_or(String::new(), |root| root.to_string_lossy().into());
        send(
            Request::NewPrompt {
                project: Some(project),
                prompt,
                branch: popup_branch(),
            },
            false,
        )?;
        return Ok(0);
    }
    let (project, branch, reuse) = if args.has("no-project") {
        (String::new(), None, false)
    } else {
        let root = git::project_root(&folder).map_err(|_| {
            format!(
                "{} is not inside a Git repository. Use --project PATH or --no-project.",
                folder.display()
            )
        })?;
        let (branch, reuse) = match args.value("branch") {
            Some(branch) => (Some(branch), args.has("reuse")),
            None if args.has("new-worktree") => (None, false),
            None => match current_branch(&folder) {
                Some(branch) => (Some(branch), true),
                None if args.has("reuse") => {
                    return Err("--reuse needs --branch when the folder is not on a branch.".into())
                }
                None => {
                    eprintln!(
                        "This checkout is not on a branch, so the task gets its own new worktree."
                    );
                    (None, false)
                }
            },
        };
        (root.to_string_lossy().into_owned(), branch, reuse)
    };
    let task = send(
        Request::Start {
            project,
            prompt,
            model: args.value("model"),
            agent: args.value("agent"),
            branch,
            reuse,
        },
        true,
    )?;
    let id = task["id"].as_str().unwrap_or_default();
    println!(
        "Started {} · {}\n  {}",
        short(id),
        task["title"].as_str().unwrap_or_default(),
        task["worktreePath"].as_str().unwrap_or_default()
    );
    if args.has("wait") {
        return wait(id);
    }
    Ok(0)
}

/// The branch checked out in `folder`, as a full ref, when it is on one.
fn current_branch(folder: &Path) -> Option<String> {
    git::text(folder, &["symbolic-ref", "-q", "HEAD"])
        .ok()
        .filter(|reference| !reference.is_empty())
}

fn open(file: Option<&str>, thread: Option<&str>, cwd: &Path) -> Result<i32, String> {
    let tasks = history()?;
    let (path, line) = match file {
        None => (None, None),
        Some(file) => {
            // Accept path:LINE and path:LINE:COLUMN, as compilers print them.
            let mut parts = file.rsplitn(3, ':').collect::<Vec<_>>();
            parts.reverse();
            let numbers = parts.iter().skip(1).all(|part| part.parse::<u32>().is_ok());
            let (path, line) = if parts.len() > 1 && numbers && !cwd.join(file).exists() {
                (parts[0], parts[1].parse::<u32>().ok())
            } else {
                (file, None)
            };
            let full = std::fs::canonicalize(cwd.join(path))
                .map_err(|_| format!("{path} does not exist."))?;
            (Some(full), line)
        }
    };
    let task = match (thread, &path) {
        (None, Some(full)) => select_thread(&tasks, None, full.parent().unwrap_or(cwd))?,
        _ => select_thread(&tasks, thread, cwd)?,
    };
    let file = match &path {
        None => None,
        Some(full) => {
            let root = std::fs::canonicalize(&task.worktree_path).map_err(|e| e.to_string())?;
            let relative = full.strip_prefix(&root).map_err(|_| {
                format!(
                    "{} is outside the worktree of \"{}\" ({}).",
                    full.display(),
                    task.title,
                    root.display()
                )
            })?;
            Some(relative.to_string_lossy().replace('\\', "/"))
        }
    };
    // Sub-threads are shown inside their parent's chat.
    let shown = match &task.parent_id {
        Some(parent) if file.is_none() => parent.clone(),
        _ => task.id.clone(),
    };
    send(
        Request::Open {
            task_id: shown,
            file,
            line,
        },
        false,
    )?;
    Ok(0)
}

/// Sends a request to the app, starting the app first if it is not running.
/// `background` starts it without bringing it to the front.
fn send(request: Request, background: bool) -> Result<Value, String> {
    let dir = data_dir()?;
    if let Some(reply) = ipc::call(&dir, &request) {
        return reply;
    }
    launch(background)?;
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        std::thread::sleep(Duration::from_millis(250));
        match ipc::call(&dir, &Request::Ping) {
            Some(Ok(_)) => break,
            Some(Err(error)) => return Err(error),
            None if Instant::now() > deadline => {
                return Err("heffatron2000 did not start in time. If it is open, quit and reopen it so it can accept ht2 requests.".into())
            }
            None => {}
        }
    }
    ipc::call(&dir, &request).unwrap_or_else(|| Err("heffatron2000 stopped answering.".into()))
}

fn launch(background: bool) -> Result<(), String> {
    let exe = std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    // `open` starts an app bundle the way Finder does, optionally behind other windows.
    #[cfg(target_os = "macos")]
    if let Some(bundle) = exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
    {
        let mut command = Command::new("/usr/bin/open");
        if background {
            command.arg("-g");
        }
        let status = command.arg(bundle).status().map_err(|e| e.to_string())?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("Could not open {}.", bundle.display()))
        };
    }
    let _ = background;
    let mut command = Command::new(&exe);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Detach so closing the terminal or pressing Ctrl+C does not quit the app.
    #[cfg(unix)]
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || {
            libc::setsid();
            Ok(())
        });
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0008 | 0x0000_0200);
    command
        .spawn()
        .map_err(|e| format!("Could not start heffatron2000: {e}"))?;
    Ok(())
}

/// All saved threads, newest first.
fn history() -> Result<Vec<Task>, String> {
    let path = data_dir()?.join("margin.sqlite3");
    if !path.exists() {
        return Ok(vec![]);
    }
    Ok(Store::open_read_only(&path)?.state()?.tasks)
}

fn canonical(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.into())
}

/// The thread a command acts on. A query matches an ID prefix, then part of a
/// title. Without one: the thread whose worktree contains `cwd` (the innermost,
/// then the newest), else the newest active thread in `cwd`'s project.
pub fn select_thread<'a>(
    tasks: &'a [Task],
    query: Option<&str>,
    cwd: &Path,
) -> Result<&'a Task, String> {
    let Some(query) = query else {
        let cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
        let inside = tasks
            .iter()
            .filter(|task| {
                !task.worktree_path.is_empty() && cwd.starts_with(canonical(&task.worktree_path))
            })
            .max_by_key(|task| {
                (
                    task.worktree_path.len(),
                    std::cmp::Reverse(position(tasks, task)),
                )
            });
        if let Some(task) = inside {
            return Ok(task);
        }
        let project = git::project_root(&cwd)
            .map_err(|_| "This folder is not in a Git project or thread worktree. Name a thread: an ID prefix or part of its title.")?;
        return tasks
            .iter()
            .find(|task| {
                task.parent_id.is_none() && !task.archived && canonical(&task.repo_path) == project
            })
            .ok_or_else(|| {
                format!(
                    "No threads for {}. Name a thread, or start one with ht2.",
                    project.display()
                )
            });
    };
    let needle = query.to_lowercase();
    let mut matches: Vec<&Task> = tasks
        .iter()
        .filter(|task| task.id.starts_with(&needle))
        .collect();
    if matches.is_empty() {
        matches = tasks
            .iter()
            .filter(|task| task.title.to_lowercase().contains(&needle))
            .collect();
    }
    if matches.len() > 1 {
        let preferred: Vec<&Task> = matches
            .iter()
            .copied()
            .filter(|task| task.parent_id.is_none() && !task.archived)
            .collect();
        if preferred.len() == 1 {
            matches = preferred;
        }
    }
    match matches.as_slice() {
        [] => Err(format!("No thread matches \"{query}\". See ht2 ls.")),
        [task] => Ok(task),
        many => Err(format!(
            "\"{query}\" matches {} threads. Use an ID prefix:\n{}",
            many.len(),
            many.iter()
                .take(10)
                .map(|task| format!("  {}  {}", short(&task.id), task.title))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

fn position(tasks: &[Task], task: &Task) -> usize {
    tasks
        .iter()
        .position(|item| item.id == task.id)
        .unwrap_or(usize::MAX)
}

/// The project a folder belongs to, including the worktree of one of its threads.
fn project_of(tasks: &[Task], cwd: &Path) -> Result<PathBuf, String> {
    if let Ok(task) = select_thread(tasks, None, cwd) {
        if !task.repo_path.is_empty() {
            return Ok(canonical(&task.repo_path));
        }
    }
    git::project_root(cwd).map_err(|_| "This folder is not in a Git project.".into())
}

fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

fn status_label(status: &str) -> &str {
    match status {
        "idle" => "Ready",
        "running" => "Working",
        "reviewing" => "Preparing review",
        "asking" => "Answering question",
        "needsApproval" => "Approval needed",
        "error" => "Needs attention",
        "interrupted" => "Interrupted",
        other => other,
    }
}

fn age(created: &str) -> String {
    let Ok(time) = chrono::DateTime::parse_from_rfc3339(created) else {
        return created.into();
    };
    let minutes = (chrono::Utc::now() - time.with_timezone(&chrono::Utc)).num_minutes();
    match minutes {
        ..1 => "just now".into(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        1440..10080 => format!("{}d ago", minutes / 1440),
        _ => time.format("%Y-%m-%d").to_string(),
    }
}

fn project_name(task: &Task) -> String {
    Path::new(&task.repo_path)
        .file_name()
        .map_or("(no project)".into(), |name| name.to_string_lossy().into())
}

fn print_threads(tasks: &[Task], as_json: bool) {
    if as_json {
        let rows: Vec<Value> = tasks
            .iter()
            .map(|task| {
                json!({
                    "id": task.id,
                    "title": task.title,
                    "status": task.status,
                    "archived": task.archived,
                    "project": task.repo_path,
                    "worktreePath": task.worktree_path,
                    "branch": task.branch,
                    "harness": task.harness,
                    "model": task.model,
                    "createdAt": task.created_at,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).unwrap_or_default()
        );
        return;
    }
    if tasks.is_empty() {
        println!("No threads.");
        return;
    }
    let width = tasks
        .iter()
        .map(|task| project_name(task).chars().count())
        .max()
        .unwrap_or(0)
        .min(24);
    for task in tasks {
        let title: String = task.title.chars().take(60).collect();
        let project: String = project_name(task).chars().take(width).collect();
        println!(
            "{}  {:<16}  {:<width$}  {}  · {}",
            short(&task.id),
            status_label(&task.status),
            project,
            title,
            age(&task.created_at),
        );
    }
}

/// The latest change brief as Markdown, with its saved diff excerpts.
pub fn brief(task: &Task) -> String {
    let Some(snapshot) = task.snapshots.last() else {
        return String::new();
    };
    let mut out = format!(
        "# {}\n\nSaved review {} · {} · base {}\n",
        task.title,
        task.snapshots.len(),
        snapshot.created_at,
        &snapshot.base_commit[..snapshot.base_commit.len().min(12)]
    );
    if snapshot.stale {
        out += "\n> Files changed after this snapshot. This review is preserved, not current verification.\n";
    }
    if let Some(error) = &snapshot.review_error {
        out += &format!("\n> Review generation failed: {error}\n");
    }
    let Some(review) = &snapshot.review else {
        out += if snapshot.hunks.is_empty() {
            "\nNo changes in this snapshot.\n"
        } else {
            "\nThe patch is saved, but there is no brief yet. Print it with ht2 diff.\n"
        };
        return out;
    };
    out += &format!("\n{}\n", review.summary.trim());
    for step in &review.steps {
        out += &format!("\n## {}\n\n{}\n", step.title, step.explanation.trim());
        for hunk in snapshot
            .hunks
            .iter()
            .filter(|hunk| step.hunk_ids.contains(&hunk.id))
        {
            out += &format!(
                "\n`{}` {}\n\n```diff\n{}\n```\n",
                hunk.file,
                hunk.header,
                hunk.diff.trim_end()
            );
        }
        for risk in &step.risks {
            out += &format!("\n> Keep in mind: {}\n", risk.trim());
        }
    }
    let covered = |id: &String| review.steps.iter().any(|step| step.hunk_ids.contains(id));
    let unexplained = snapshot
        .hunks
        .iter()
        .filter(|hunk| !covered(&hunk.id))
        .count();
    out += &format!(
        "\n---\n\n{} files · {} hunks · {}\n",
        snapshot.files.len(),
        snapshot.hunks.len(),
        if unexplained > 0 {
            format!("{unexplained} unexplained")
        } else {
            "all saved hunks mapped".into()
        }
    );
    if !review.limitations.is_empty() {
        out += "\n## What this review does not establish\n\n";
        for limitation in &review.limitations {
            out += &format!("- {}\n", limitation.trim());
        }
    }
    out
}

/// Waits until a thread is no longer active. Exit code 0 when it is ready, 1 when
/// it failed or was interrupted, and 3 when the app closed first.
fn wait(task_id: &str) -> Result<i32, String> {
    let dir = data_dir()?;
    let mut told_approval = false;
    let mut unreachable = 0;
    loop {
        let task = history()?
            .into_iter()
            .find(|task| task.id == task_id)
            .ok_or("The thread was not found.")?;
        if !ACTIVE.contains(&task.status.as_str()) {
            return Ok(match task.status.as_str() {
                "idle" => {
                    println!("{} Ready · {}", short(&task.id), task.title);
                    0
                }
                status => {
                    eprintln!(
                        "{} {} · {}{}",
                        short(&task.id),
                        status_label(status),
                        task.title,
                        task.error
                            .map(|error| format!("\n{error}"))
                            .unwrap_or_default()
                    );
                    1
                }
            });
        }
        if task.status == "needsApproval" && !told_approval {
            eprintln!("Waiting for an approval in heffatron2000 · {}", task.title);
        }
        told_approval = task.status == "needsApproval";
        unreachable = if ipc::call(&dir, &Request::Ping).is_none() {
            unreachable + 1
        } else {
            0
        };
        if unreachable >= 3 {
            eprintln!(
                "heffatron2000 closed while \"{}\" was active. Its turn was interrupted.",
                task.title
            );
            return Ok(3);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn edit(file: &Path) -> Result<i32, String> {
    let editor = std::env::var("VISUAL")
        .ok()
        .or_else(|| std::env::var("EDITOR").ok())
        .filter(|editor| !editor.trim().is_empty())
        .or_else(|| {
            crate::terminal::find_nvim(std::env::var_os("PATH").as_deref(), Path::new("."))
                .ok()
                .map(|path| path.to_string_lossy().into_owned())
        });
    let Some(editor) = editor else {
        println!("{}", file.display());
        return Ok(0);
    };
    // Editors such as "code --wait" carry their own arguments.
    let mut words = editor.split_whitespace();
    let program = words.next().ok_or("$EDITOR is empty.")?;
    let status = Command::new(program)
        .args(words)
        .arg(file)
        .status()
        .map_err(|e| format!("Could not run {program}: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

fn doctor() -> Result<i32, String> {
    let mut healthy = true;
    let report = |ok: Option<bool>, text: String| {
        let mark = match ok {
            Some(true) => "✓",
            Some(false) => "✗",
            None => "–",
        };
        println!("{mark} {text}");
    };
    let dir = data_dir()?;
    match ipc::call(&dir, &Request::Ping) {
        Some(Ok(value)) => report(
            Some(true),
            format!("heffatron2000 is running (pid {})", value["pid"]),
        ),
        Some(Err(error)) => report(
            Some(false),
            format!("heffatron2000 answered with an error: {error}"),
        ),
        None => report(None, "heffatron2000 is not running".into()),
    }
    let tasks = history()?;
    report(
        Some(true),
        format!("History: {} ({} threads)", dir.display(), tasks.len()),
    );
    let config_dir = config_dir()?;
    let loaded = config::read(&config_dir);
    match &loaded.error {
        None => report(
            Some(true),
            format!("Config: {}", config_dir.join("init.lua").display()),
        ),
        Some(error) => report(Some(false), format!("init.lua: {error}")),
    }
    match git::text(&home()?, &["--version"]) {
        Ok(version) => report(Some(true), version),
        Err(_) => {
            healthy = false;
            report(
                Some(false),
                "Git was not found. Install Git before creating tasks.".into(),
            );
        }
    }
    match crate::terminal::find_nvim(std::env::var_os("PATH").as_deref(), Path::new(".")) {
        Ok(path) => report(Some(true), format!("Neovim: {}", path.display())),
        Err(error) => report(Some(false), error),
    }
    let saved = if dir.join("margin.sqlite3").exists() {
        Store::open_read_only(&dir.join("margin.sqlite3"))?.settings()?
    } else {
        Default::default()
    };
    let config = loaded.config.unwrap_or_default();
    let default_agent = config.agent.clone().unwrap_or(saved.harness.clone());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cwd = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
    for agent in harness::all() {
        let info = agent.info();
        let executable = config
            .executables
            .get(&info.id)
            .or_else(|| saved.executables.get(&info.id))
            .cloned()
            .unwrap_or(info.default_executable.clone());
        let result = runtime.block_on(async {
            let version = agent.version(&executable).await?;
            let (signed_in, label) = agent.account(&executable, &cwd).await?;
            Ok::<_, String>((version, signed_in, label))
        });
        let default = if info.id == default_agent {
            " (default)"
        } else {
            ""
        };
        match result {
            Ok((version, true, label)) => report(
                Some(true),
                format!(
                    "{}{default}: {version}{}",
                    info.name,
                    label.map(|label| format!(" · {label}")).unwrap_or_default()
                ),
            ),
            Ok((version, false, _)) => {
                healthy &= info.id != default_agent;
                report(
                    Some(false),
                    format!("{}{default}: {version} · not signed in", info.name),
                );
            }
            Err(error) => {
                healthy &= info.id != default_agent;
                report(
                    if default.is_empty() {
                        None
                    } else {
                        Some(false)
                    },
                    format!("{}{default}: {error}", info.name),
                );
            }
        }
    }
    match which::which("ht2") {
        Ok(path) => report(Some(true), format!("ht2 on PATH: {}", path.display())),
        Err(_) => report(
            Some(false),
            "ht2 is not on PATH. Run ht2 install, or open the installed app once.".into(),
        ),
    }
    Ok(if healthy { 0 } else { 1 })
}
