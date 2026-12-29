//! `ht2`, the heffatron2000 command. It is the app binary run under the name
//! `ht2` (or with `--cli`). Commands that only read history open the database
//! read-only and work while the app is closed; commands that change something
//! ask the running app over [`ipc`], starting it first if needed.
pub mod install;
pub mod ipc;
pub mod service;
pub mod update;

use crate::{
    app_actions::{ActionResult, AppAction, Chat, Edge, NewChat, Open},
    config, git, harness,
    model::Task,
    store::Store,
};
use base64::Engine;
use ipc::{BrowserRequest, Request};
use serde_json::{json, Value};
use std::{
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const IDENTIFIER: &str = "dev.heffatron2000.desktop";
/// A turn is in progress. A thread that is "asking" has finished its turn with a
/// question for the user, so waiting on it ends.
const ACTIVE: [&str; 2] = ["running", "needsApproval"];

const HELP: &str = "ht2 — heffatron2000 from the terminal

Usage:
  ht2                     Turn this terminal tab into a chat in this folder
  ht2 PROMPT…             The same, sending PROMPT as the first message
  ht2 -                   Read the first message from stdin
  … | ht2                 The same, for piped text
  ht2 new PROMPT…         The same, for prompts that start with a command name
  ht2 resume [THREAD]     Turn this terminal tab into an existing thread's chat
  ht2 browse [ADDRESS]    Turn this terminal tab into a browser: an address, a domain,
                          localhost:PORT, a local HTML file such as ./index.html, or
                          words to search for (also ht2 b, ht2 open)
  ht2 browser COMMAND     Read and drive the app's browser tabs: list, open, navigate,
                          read, click, type, eval, screenshot (see ht2 browser help)

  ht2 workspace COMMAND   Make, list, show, rename and close workspaces (see ht2 layout help)
  ht2 tab COMMAND         Open, move, focus, close and type into tabs
  ht2 pane COMMAND        Split, swap, resize and focus panes
  ht2 actions [JSON|-]    Apply a JSON array of app actions, as Heff and init.lua use

  ht2 ls                  List threads (--archived, --all, --json)
  ht2 status              Threads for this folder's project (--json)
  ht2 cd [THREAD]         Print a thread's worktree path: cd \"$(ht2 cd)\"
  ht2 diff [THREAD]       Print the latest saved patch
  ht2 wait [THREAD]       Wait for a thread's turn to finish; non-zero if it failed
  ht2 archive [THREAD]    Archive a thread (unarchive restores it)
  ht2 config [--path]     Edit init.lua in $VISUAL or $EDITOR
  ht2 doctor              Check git, Neovim, the agent CLIs and the app
  ht2 install             Put ht2 on your PATH for this build of the app
  ht2 daemon              Run heffatron2000's threads and terminals without a window, until
                          stopped with Ctrl+C. The app starts one itself when none runs
  ht2 daemon stop         Stop the running daemon, with its agents and shells
  ht2 daemon enable       Start the daemon at login, and at boot on Linux (disable undoes it)
  ht2 update [--check]    Update this ht2 and its daemon, on machines without the app

  ht2 pair                Print a code (and QR code) that pairs another device with this one's
                          group (--scope read|chat|full, default full)
  ht2 pair CODE           Join the group of the device that printed CODE
  ht2 devices             The group's devices: which answer, their versions and config commits
  ht2 unpair DEVICE       Remove a device from the group, on every member
  ht2 home DEVICE         Make a device's daemon the group's home
  ht2 config clone [DEVICE]  Replace this computer's config with a clone of a device's (the
                          home daemon's by default), which Git then pushes to and pulls from
  ht2 portal DEVICE PORT  Reach a port on a device's localhost, such as its dev server, at the
                          same port here (or another when that one is taken)

Inside a heffatron2000 terminal, the chat replaces that terminal's tab. Anywhere else,
it opens in the workspace for this folder, which is created if there is none.

Starting a chat (by default it works in the current checkout, on its branch, or
directly in the folder outside Git):
  -p, --project PATH      Folder to work in (default: the current folder)
      --new-worktree      Give the chat its own new worktree instead of the current checkout
  -b, --branch NAME       Give the chat a new worktree from this local or remote-tracking branch
  -a, --agent ID          Agent CLI, such as codex or claude
  -m, --model NAME        Model for this thread
  -w, --wait              Wait for the first turn to finish (outside the app only)
      --background        Open the chat in this folder's workspace without switching to it,
                          moving focus or replacing this terminal

THREAD is an ID prefix or part of a title. Without one, ht2 uses the thread whose
worktree contains the current folder, or the newest thread in this project.";

const BROWSER_HELP: &str = "ht2 browser — read and drive heffatron2000's browser tabs

Usage:
  ht2 browser list [--json]            Browser tabs in every workspace: ID, title, address and
                                       workspace (also ls)
  ht2 browser open ADDRESS…            Open a new tab in this folder's workspace; prints its ID
  ht2 browser navigate ADDRESS…        Load an address in the tab (also go)
  ht2 browser read [--json]            The page's text, then its interactive elements, numbered
  ht2 browser click TARGET             Click an element
  ht2 browser type TARGET TEXT…        Replace an element's text (--submit then presses Enter)
  ht2 browser eval SCRIPT…             Run JavaScript in the page and print its result
                                       (SCRIPT - reads it from stdin)
  ht2 browser screenshot [FILE]        Save the visible page as a PNG (default browser-ID.png)

Every command after open takes -t, --tab ID (an ID prefix from list). Without it, ht2
uses the tab it last opened or used, or else the only browser tab.

Tabs work in any workspace, not only the one on screen: ht2 never switches workspaces or
brings the app forward, and a tab that has not been shown yet loads hidden when a command
needs its page.

ADDRESS is what you would type in the address bar: an address, a domain, localhost:PORT,
a local file such as ./index.html or ~/notes/page.html, or words to search for.
TARGET is an element's number from the latest read, or a CSS selector.
SCRIPT is an expression, such as document.title, or statements ending in a return; it
may use await. Strings print as they are, anything else as JSON.";

const LAYOUT_HELP: &str = "ht2 workspace, tab, pane, actions — arrange heffatron2000's window

Usage:
  ht2 workspace new [FOLDER] [--name NAME] [OPEN]   A workspace in FOLDER (default: here),
                                                    with a terminal unless OPEN says otherwise
  ht2 workspace ls [--json]                         Workspaces, their panes and tabs; * is on screen
  ht2 workspace show WORKSPACE                      Put a workspace on screen
  ht2 workspace rename WORKSPACE NAME…
  ht2 workspace close WORKSPACE
  ht2 tab open [--workspace ID | --pane ID] OPEN    A new tab, by default in a pane of this
                                                    terminal's or this folder's workspace
  ht2 tab move TAB PANE [--before TAB]
  ht2 tab focus TAB
  ht2 tab close TAB
  ht2 tab type TAB TEXT…                            Type at a shell's prompt, without Enter
  ht2 pane split EDGE [--pane ID | --tab ID] [OPEN] EDGE is left, right, top or bottom; with
                                                    --tab and no OPEN, moves that tab instead
  ht2 pane swap PANE PANE
  ht2 pane resize PANE RATIO                        RATIO from 0.1 to 0.9 of its split
  ht2 pane focus PANE
  ht2 actions [JSON | -]                            A JSON array of app actions, as in CONFIG.md;
                                                    - or nothing reads it from stdin

OPEN, what a new tab holds (default: a terminal):
      --terminal [--cwd DIR]  A shell, in DIR
      --chat THREAD           An existing thread's chat (an ID prefix or part of its title)
      --prompt TEXT           A new chat, started on TEXT (- reads it from stdin); also
                              --new-chat for one without a prompt, and with either:
                              -p, --project DIR, -a, --agent ID, -m, --model NAME, --title TEXT,
                              -b, --branch NAME (checked out, existing or new), or
                              --worktree PATH (an existing checkout)
      --browser ADDRESS       A web page
      --file PATH [--line N]  Neovim on a file

Nothing here switches workspace, moves focus or brings the app forward unless you ask:
--focus on new, open and split, or the show and focus commands. WORKSPACE, PANE and TAB
are IDs, or prefixes of them, from ht2 workspace ls. Without one, commands act where ht2
runs: this terminal's tab in the app, else the workspace for this folder.

Each command prints what it did with the IDs it made; --json prints the results as JSON.

--device NAME runs any of these on another device in the group, in its workspaces: folders
and paths are then relative to its home folder, and threads and other IDs are its full IDs.";

/// A parsed `ht2 workspace`, `tab`, `pane` or `actions` command: the app actions to send,
/// and how to show the answer.
#[derive(Debug, PartialEq)]
pub struct ActionsCommand {
    pub actions: Vec<AppAction>,
    pub json: bool,
}

/// Flags that say what a new tab holds.
const OPEN_FLAGS: &[(&str, Option<char>, bool)] = &[
    ("terminal", None, false),
    ("cwd", None, true),
    ("chat", None, true),
    ("prompt", None, true),
    ("new-chat", None, false),
    ("project", Some('p'), true),
    ("agent", Some('a'), true),
    ("model", Some('m'), true),
    ("title", None, true),
    ("branch", Some('b'), true),
    ("worktree", None, true),
    ("browser", None, true),
    ("file", None, true),
    ("line", None, true),
];

/// What the OPEN flags ask for, if any. Browser addresses are made web addresses as the
/// address bar does, relative to `cwd`.
fn open_from(args: &Args, cwd: &Path) -> Result<Option<Open>, String> {
    let chat_flags = ["project", "agent", "model", "title", "branch", "worktree"];
    let new_chat = args.has("prompt") || args.has("new-chat");
    let mut opens = Vec::new();
    if args.has("terminal") || args.has("cwd") {
        opens.push(Open::Terminal {
            cwd: args.value("cwd"),
        });
    }
    if let Some(thread) = args.value("chat") {
        opens.push(Open::Chat(Chat::Thread(thread)));
    }
    if new_chat {
        opens.push(Open::Chat(Chat::New(NewChat {
            prompt: args.value("prompt"),
            title: args.value("title"),
            agent: args.value("agent"),
            model: args.value("model"),
            folder: args.value("project"),
            branch: args.value("branch"),
            worktree: args.value("worktree"),
        })));
    } else if let Some(flag) = chat_flags.iter().find(|flag| args.has(flag)) {
        return Err(format!(
            "--{flag} is for a new chat: add --prompt TEXT or --new-chat."
        ));
    }
    if let Some(address) = args.value("browser") {
        opens.push(Open::Browser(ipc::page_address(&address, cwd)?));
    }
    if let Some(path) = args.value("file") {
        let line = args
            .value("line")
            .map(|line| {
                line.parse::<u32>()
                    .map_err(|_| format!("--line {line} is not a line number."))
            })
            .transpose()?;
        opens.push(Open::File { path, line });
    } else if args.has("line") {
        return Err("--line goes with --file.".into());
    }
    match opens.len() {
        0 | 1 => Ok(opens.pop()),
        _ => Err("Open one thing: a terminal, a chat, a browser page or a file.".into()),
    }
}

/// Parses `ht2 workspace|tab|pane|actions …` into app actions, for a request from `cwd`.
/// `ht2 workspace ls` is not one: it reads the layout instead.
pub fn actions_command(
    command: &str,
    args: &[String],
    cwd: &Path,
) -> Result<ActionsCommand, String> {
    let json_flag = ("json", None, false);
    let focus_flag = ("focus", None, false);
    if command == "actions" {
        let args = Args::parse(args, &[json_flag])?;
        let text = args.positional.join(" ");
        let actions: Vec<AppAction> = serde_json::from_str(&text)
            .map_err(|e| format!("The actions are not a valid JSON array of app actions: {e}"))?;
        return Ok(ActionsCommand {
            actions,
            json: args.has("json"),
        });
    }
    let (sub, rest) = args
        .split_first()
        .ok_or_else(|| format!("Name a {command} command. See ht2 layout help."))?;
    let with = |extra: &[(&'static str, Option<char>, bool)], open: bool| {
        let mut spec = vec![json_flag];
        spec.extend_from_slice(extra);
        if open {
            spec.extend_from_slice(OPEN_FLAGS);
        }
        Args::parse(rest, &spec)
    };
    let unknown = || format!("Unknown command ht2 {command} {sub}. See ht2 layout help.");
    let positional = |args: &Args, count: usize, usage: &str| {
        if args.positional.len() == count {
            Ok(args.positional.clone())
        } else {
            Err(format!("Usage: ht2 {command} {sub} {usage}"))
        }
    };
    let (action, args) = match (command, sub.as_str()) {
        ("workspace", "new") => {
            let args = with(&[("name", None, true), focus_flag], true)?;
            let action = AppAction::NewWorkspace {
                folder: args.single()?.map(String::from),
                name: args.value("name"),
                open: open_from(&args, cwd)?,
                focus: args.has("focus"),
                label: None,
            };
            (action, args)
        }
        ("workspace", "show" | "select" | "focus") => {
            let args = with(&[], false)?;
            let [workspace] = <[String; 1]>::try_from(positional(&args, 1, "WORKSPACE")?).unwrap();
            (AppAction::SelectWorkspace { workspace }, args)
        }
        ("workspace", "rename") => {
            let args = with(&[], false)?;
            let Some((workspace, name)) =
                args.positional.split_first().filter(|(_, n)| !n.is_empty())
            else {
                return Err(format!("Usage: ht2 {command} {sub} WORKSPACE NAME…"));
            };
            let action = AppAction::RenameWorkspace {
                workspace: workspace.clone(),
                name: name.join(" "),
            };
            (action, args)
        }
        ("workspace", "close") => {
            let args = with(&[], false)?;
            let [workspace] = <[String; 1]>::try_from(positional(&args, 1, "WORKSPACE")?).unwrap();
            (AppAction::CloseWorkspace { workspace }, args)
        }
        ("tab", "open" | "new") => {
            let args = with(
                &[("workspace", None, true), ("pane", None, true), focus_flag],
                true,
            )?;
            positional(&args, 0, "[--workspace ID | --pane ID] OPEN")?;
            let action = AppAction::OpenTab {
                workspace: args.value("workspace"),
                pane: args.value("pane"),
                open: open_from(&args, cwd)?.unwrap_or(Open::Terminal { cwd: None }),
                focus: args.has("focus"),
                label: None,
            };
            (action, args)
        }
        ("tab", "move") => {
            let args = with(&[("before", None, true)], false)?;
            let [tab, pane] =
                <[String; 2]>::try_from(positional(&args, 2, "TAB PANE [--before TAB]")?).unwrap();
            let before = args.value("before");
            (AppAction::MoveTab { tab, pane, before }, args)
        }
        ("tab", "focus") => {
            let args = with(&[], false)?;
            let [tab] = <[String; 1]>::try_from(positional(&args, 1, "TAB")?).unwrap();
            (
                AppAction::Focus {
                    tab: Some(tab),
                    pane: None,
                },
                args,
            )
        }
        ("tab", "close") => {
            let args = with(&[], false)?;
            let [tab] = <[String; 1]>::try_from(positional(&args, 1, "TAB")?).unwrap();
            (AppAction::CloseTab { tab }, args)
        }
        ("tab", "type") => {
            let args = with(&[], false)?;
            let Some((tab, text)) = args.positional.split_first().filter(|(_, t)| !t.is_empty())
            else {
                return Err(format!("Usage: ht2 {command} {sub} TAB TEXT…"));
            };
            let action = AppAction::Type {
                tab: tab.clone(),
                text: text.join(" "),
                run: false,
            };
            (action, args)
        }
        ("pane", "split") => {
            let args = with(
                &[("pane", None, true), ("tab", None, true), focus_flag],
                true,
            )?;
            let [edge] = <[String; 1]>::try_from(positional(
                &args,
                1,
                "EDGE [--pane ID | --tab ID] [OPEN]",
            )?)
            .unwrap();
            let edge: Edge = serde_json::from_value(serde_json::Value::String(edge.clone()))
                .map_err(|_| format!("{edge} is not an edge: use left, right, top or bottom."))?;
            let action = AppAction::Split {
                pane: args.value("pane"),
                tab: args.value("tab"),
                edge,
                open: open_from(&args, cwd)?,
                focus: args.has("focus"),
                label: None,
            };
            (action, args)
        }
        ("pane", "swap") => {
            let args = with(&[], false)?;
            let [pane, with] = <[String; 2]>::try_from(positional(&args, 2, "PANE PANE")?).unwrap();
            (AppAction::SwapPanes { pane, with }, args)
        }
        ("pane", "resize") => {
            let args = with(&[], false)?;
            let [pane, ratio] =
                <[String; 2]>::try_from(positional(&args, 2, "PANE RATIO")?).unwrap();
            let ratio: f64 = ratio
                .parse()
                .map_err(|_| format!("{ratio} is not a ratio from 0.1 to 0.9."))?;
            (AppAction::Resize { pane, ratio }, args)
        }
        ("pane", "focus") => {
            let args = with(&[], false)?;
            let [pane] = <[String; 1]>::try_from(positional(&args, 1, "PANE")?).unwrap();
            (
                AppAction::Focus {
                    tab: None,
                    pane: Some(pane),
                },
                args,
            )
        }
        _ => return Err(unknown()),
    };
    Ok(ActionsCommand {
        actions: vec![action],
        json: args.has("json"),
    })
}

/// A parsed `ht2 browser` command: the request for the app, and how to show its answer.
#[derive(Debug, PartialEq)]
pub struct BrowserCommand {
    pub request: BrowserRequest,
    pub json: bool,
    /// Where `screenshot` saves its PNG, when FILE was given.
    pub output: Option<PathBuf>,
}

/// Parses the arguments after `ht2 browser`, for a request from the folder `cwd`.
pub fn browser_command(args: &[String], cwd: &Path) -> Result<BrowserCommand, String> {
    let (action, rest) = args
        .split_first()
        .ok_or("Name a browser command. See ht2 browser help.")?;
    let tab_flag = ("tab", Some('t'), true);
    let json_flag = ("json", None, false);
    let spec: &[(&'static str, Option<char>, bool)] = match action.as_str() {
        "list" | "ls" => &[json_flag],
        "open" => &[],
        "read" => &[tab_flag, json_flag],
        "type" => &[tab_flag, ("submit", None, false)],
        "navigate" | "go" | "click" | "eval" | "screenshot" => &[tab_flag],
        other => {
            return Err(format!(
                "Unknown browser command {other}. See ht2 browser help."
            ))
        }
    };
    let args = Args::parse(rest, spec)?;
    let tab = args.value("tab");
    let words = args.positional.join(" ");
    let mut output = None;
    let needs = |what: &str| format!("{action} needs {what}. See ht2 browser help.");
    let request = match action.as_str() {
        "list" | "ls" => {
            args.single()?
                .map_or(Ok(()), |_| Err("list takes no arguments."))?;
            BrowserRequest::List
        }
        "open" => BrowserRequest::Open {
            address: words,
            folder: cwd.to_string_lossy().into(),
            tab: None,
        },
        "navigate" | "go" => {
            if words.trim().is_empty() {
                return Err(needs("an address"));
            }
            // A file relative to this folder, which the app does not know.
            let address = match crate::paths::local_page(&words, cwd) {
                Some(file) => file?,
                None => words,
            };
            BrowserRequest::Navigate { tab, address }
        }
        "read" => {
            args.single()?
                .map_or(Ok(()), |_| Err("read takes no arguments."))?;
            BrowserRequest::Read { tab }
        }
        "click" => BrowserRequest::Click {
            tab,
            target: args.single()?.ok_or_else(|| needs("a TARGET"))?.into(),
        },
        "type" => match args.positional.as_slice() {
            [target, text @ ..] if !text.is_empty() => BrowserRequest::Type {
                tab,
                target: target.clone(),
                text: text.join(" "),
                submit: args.has("submit"),
            },
            _ => return Err(needs("a TARGET and TEXT")),
        },
        "eval" => {
            if words.trim().is_empty() {
                return Err(needs("a SCRIPT"));
            }
            BrowserRequest::Eval { tab, script: words }
        }
        "screenshot" => {
            output = args.single()?.map(|file| cwd.join(file));
            BrowserRequest::Screenshot { tab }
        }
        _ => unreachable!(),
    };
    Ok(BrowserCommand {
        request,
        json: args.has("json"),
        output,
    })
}

/// The arguments when this process was started as the CLI rather than the app.
pub fn invocation() -> Option<Vec<String>> {
    let mut args = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned());
    let program = args.next()?;
    let rest: Vec<String> = args.collect();
    let name = Path::new(&program).file_stem()?.to_string_lossy();
    if name.eq_ignore_ascii_case("git-remote-ht2") {
        return Some([vec!["git-remote-ht2".to_string()], rest].concat());
    }
    if name.eq_ignore_ascii_case("ht2") {
        // Services and the app start the daemon as `--cli daemon`, whichever binary it is.
        Some(match rest.first() {
            Some(flag) if flag == "--cli" => rest[1..].to_vec(),
            _ => rest,
        })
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
            command @ ("new" | "ls" | "list" | "status" | "resume" | "browse" | "b" | "open"
            | "browser" | "cd" | "diff" | "wait" | "archive" | "unarchive" | "config"
            | "doctor" | "install" | "help" | "version" | "workspace" | "workspaces"
            | "tab" | "pane" | "actions" | "layout" | "daemon" | "update" | "pair"
            | "unpair" | "devices" | "home" | "portal" | "git-remote-ht2"),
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
            println!("ht2 {}", update::VERSION);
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
        "diff" => {
            let args = Args::parse(rest, &[])?;
            let tasks = history()?;
            let task = select_thread(&tasks, args.single()?, &cwd)?;
            let Some(snapshot) = task.snapshots.last() else {
                return Err(format!("\"{}\" has no saved change yet.", task.title));
            };
            print!("{}", snapshot.diff);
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
        "resume" => {
            let args = Args::parse(rest, &[])?;
            let tasks = history()?;
            let task = select_thread(&tasks, args.single()?, &cwd)?;
            // Sub-threads are shown inside their parent's chat.
            let shown = match &task.parent_id {
                Some(parent) => parent.clone(),
                None => task.id.clone(),
            };
            send(
                Request::Resume {
                    task_id: shown,
                    folder: cwd.to_string_lossy().into(),
                    terminal: app_terminal(),
                },
                false,
            )?;
            Ok(0)
        }
        "browse" | "b" | "open" => {
            let args = Args::parse(rest, &[])?;
            let reply = send(
                Request::Browse {
                    address: args.positional.join(" "),
                    folder: cwd.to_string_lossy().into(),
                    terminal: app_terminal(),
                },
                false,
            )?;
            if app_terminal().is_none() {
                println!("Opened {}", reply["url"].as_str().unwrap_or_default());
            }
            Ok(0)
        }
        "browser" => browser(rest, &cwd),
        "workspace" | "workspaces" | "tab" | "pane" | "actions" | "layout" => {
            layout(command, rest, &cwd)
        }
        "config" if rest.first().is_some_and(|arg| arg == "clone") => config_clone(&rest[1..]),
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
        "daemon" => daemon(rest),
        "pair" | "unpair" | "devices" | "home" => devices(command, rest),
        "portal" => portal(rest),
        "git-remote-ht2" => git_remote(rest),
        "update" => {
            let args = Args::parse(rest, &[("check", None, false), ("force", None, false)])?;
            args.single()?;
            update::command(args.has("check"), args.has("force"), &data_dir()?)
        }
        "install" => {
            let exe = std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            println!("{}", install::install(&exe, true)?);
            Ok(0)
        }
        _ => unreachable!(),
    }
}

/// `ht2 daemon`: serves this data folder's threads and terminals to clients over the local
/// socket, and `ht2` requests as the app does, until it is stopped.
fn daemon(rest: &[String]) -> Result<i32, String> {
    use crate::daemon::Daemon;
    use ht2_client::transport::LocalSocket;
    let stop = match Args::parse(rest, &[])?.single()? {
        None => false,
        Some("stop") => true,
        Some(command @ ("enable" | "disable")) => {
            let message = if command == "enable" {
                let exe =
                    std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                service::enable(&exe, &data_dir()?)?
            } else {
                service::disable()?
            };
            println!("{message}");
            return Ok(0);
        }
        Some(other) => return Err(format!("Unknown daemon command {other}. See ht2 help.")),
    };
    let data_dir = data_dir()?;
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    if stop {
        return runtime.block_on(stop_daemon(&data_dir));
    }
    runtime.block_on(async move {
        // Fails when another daemon serves this data folder.
        let address = LocalSocket::address(&data_dir);
        let listener = match LocalSocket::listen(&address).await {
            Ok(listener) => listener,
            // Not a failure, so a login service started beside the app's daemon stays down.
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                eprintln!("{error}");
                return Ok(0);
            }
            Err(error) => return Err(error.to_string()),
        };
        // Until the app becomes a client of the daemon, both would write the same database.
        let app = data_dir.clone();
        if tokio::task::spawn_blocking(move || ipc::call(&app, &Request::Ping))
            .await
            .map_err(|e| e.to_string())?
            .is_some()
        {
            return Err("heffatron2000 is running and serves this data folder itself. Quit it before starting the daemon.".into());
        }
        let daemon = Daemon::open(data_dir.clone(), crate::terminal::app_bin(&data_dir))?;
        let service = daemon.service().clone();
        let dir = config_dir()?;
        service.set_config_dir(dir.clone());
        let _ = config::ensure(&dir, &service.legacy_config_lines().unwrap_or_default());
        daemon.follow_config(dir);
        let browsers = daemon.clone();
        let server = ipc::Server::bind(&data_dir).await?.browser(move |request| {
            let browsers = browsers.clone();
            async move { browsers.browser(request).await }
        });
        let shown = daemon.clone();
        tokio::spawn(server.run(service, move |request| shown.ui(request)));
        tokio::spawn(daemon.clone().serve(listener));
        eprintln!(
            "heffatron2000 daemon on {} is listening at {address}. Stop it with Ctrl+C.",
            daemon.device().name
        );
        // Tailscale often comes up after the daemon, which starts at login, so keep trying
        // until other devices can reach it.
        let listening = daemon.clone();
        tokio::spawn(async move {
            let mut told = false;
            loop {
                match listening.listen_on_tailnet().await {
                    Ok(remote) => {
                        eprintln!("Other devices in its group reach it at {remote}.");
                        return;
                    }
                    Err(error) if !told => {
                        eprintln!("{error} Trying again every 30 seconds.");
                        told = true;
                    }
                    Err(_) => {}
                }
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        });
        tokio::select! {
            _ = stopped() => {}
            _ = daemon.stopped() => {}
        }
        daemon.shutdown().await;
        Ok(0)
    })
}

/// Calls this computer's daemon, starting it if none runs.
fn daemon_call<T: serde::de::DeserializeOwned>(
    call: ht2_client::protocol::Call,
) -> Result<T, String> {
    use ht2_client::protocol::{Device, DeviceKind};
    let data_dir = data_dir()?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let device = Device {
            id: "ht2".into(),
            name: "ht2".into(),
            kind: DeviceKind::Cli,
        };
        let client = crate::daemon::connect(&data_dir, device, vec![], None).await?;
        client.call_as(call).await
    })
}

/// A device in the group by name, or by a prefix of its key.
fn find_device(name: &str) -> Result<ht2_client::protocol::Member, String> {
    use ht2_client::protocol::{Call, Group};
    let group: Group = daemon_call(Call::Group)?;
    let live = group.members.into_iter().filter(|member| !member.revoked);
    let matches: Vec<_> = live
        .filter(|member| member.name.eq_ignore_ascii_case(name) || member.key.starts_with(name))
        .collect();
    match matches.len() {
        1 => Ok(matches.into_iter().next().unwrap()),
        0 => Err(format!(
            "No device in the group is called {name}. See ht2 devices."
        )),
        _ => Err(format!(
            "More than one device is called {name}; use its key from ht2 devices --json."
        )),
    }
}

/// `ht2 portal DEVICE PORT`: serves `PORT` on another device's loopback at the same port
/// here, or another when it is taken, until it is stopped.
fn portal(rest: &[String]) -> Result<i32, String> {
    use ht2_client::{
        portal,
        tailnet::{Identity, Tailnet},
    };
    let args = Args::parse(rest, &[])?;
    let [name, port] = args.positional.as_slice() else {
        return Err("Name the device and its port: ht2 portal DEVICE PORT".into());
    };
    let port: u16 = port
        .parse()
        .map_err(|_| format!("{port} is not a port number."))?;
    let device = find_device(name)?;
    let address = device.address.as_deref().ok_or_else(|| {
        format!(
            "{} has no address; it is a client, not a daemon.",
            device.name
        )
    })?;
    let address = format!("{}@{address}", device.key);
    let identity = Identity::load_or_create(&data_dir()?).map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let transport = std::sync::Arc::new(Tailnet::new(std::sync::Arc::new(identity)));
        // Checked once up front, so a refusal shows here instead of as a closed connection.
        portal::open(&*transport, &address, port).await?;
        let (listener, local) = portal::bind(port).map_err(|e| e.to_string())?;
        println!(
            "Port {port} on {} is at http://localhost:{local} here. Stop with Ctrl+C.",
            device.name
        );
        tokio::select! {
            served = portal::serve(listener, transport, address, port) => served.map_err(|e| e.to_string())?,
            _ = stopped() => {}
        }
        Ok(0)
    })
}

/// `git-remote-ht2 REMOTE ht2://DEVICE/config`, which Git runs for `ht2://` remotes:
/// answers Git's `capabilities` and `connect` commands, then joins Git to `git
/// upload-pack` or `git receive-pack` on that device's daemon.
fn git_remote(rest: &[String]) -> Result<i32, String> {
    use crate::config_repo::{GitOpen, GitRequest, GitService};
    use ht2_client::{
        connection::write_line,
        portal::first_line,
        protocol::Refusal,
        tailnet::{Identity, Tailnet},
        transport::Transport,
    };
    use std::io::{BufRead, Write};
    let url = rest
        .get(1)
        .or(rest.first())
        .ok_or("git-remote-ht2 is run by Git for ht2:// remotes, such as ht2://pi/config.")?;
    let name = url
        .strip_prefix("ht2://")
        .and_then(|rest| rest.strip_suffix("/config").or(Some(rest)))
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .ok_or_else(|| format!("{url} is not a device's config; use ht2://DEVICE/config."))?;
    let device = find_device(name)?;
    let address = device.address.as_deref().ok_or_else(|| {
        format!(
            "{} is a client, not a daemon, so it has no config.",
            device.name
        )
    })?;
    let address = format!("{}@{address}", device.key);

    // Git's commands, one per line, until it asks to connect.
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let service = loop {
        let mut line = String::new();
        if stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Ok(0);
        }
        match line.trim_end() {
            "capabilities" => {
                stdout
                    .write_all(b"connect\n\n")
                    .and_then(|()| stdout.flush())
                    .map_err(|e| e.to_string())?;
            }
            "" => return Ok(0),
            command => match command
                .strip_prefix("connect ")
                .and_then(GitService::from_git)
            {
                Some(service) => break service,
                None => {
                    return Err(format!(
                        "Git asked for {command}, which ht2 does not serve."
                    ))
                }
            },
        }
    };

    let identity = Identity::load_or_create(&data_dir()?).map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let transport = Tailnet::new(std::sync::Arc::new(identity));
        let mut stream = transport
            .connect(&address)
            .await
            .map_err(|error| format!("Could not reach {}: {error}", device.name))?;
        write_line(&mut stream, &GitRequest { git: service }).await?;
        let line = first_line(&mut stream, 4096)
            .await
            .ok_or_else(|| format!("{} closed the connection.", device.name))?;
        if let Ok(refusal) = serde_json::from_slice::<Refusal>(&line) {
            return Err(format!("{}: {}", device.name, refusal.refused));
        }
        serde_json::from_slice::<GitOpen>(&line).map_err(|_| {
            format!(
                "{}'s daemon does not serve its config. Update it.",
                device.name
            )
        })?;
        // An empty line tells Git the connection is made; from here it speaks its own protocol.
        stdout
            .write_all(b"\n")
            .and_then(|()| stdout.flush())
            .map_err(|e| e.to_string())?;
        let (mut read, mut write) = tokio::io::split(stream);
        tokio::spawn(async move {
            let _ = tokio::io::copy(&mut tokio::io::stdin(), &mut write).await;
        });
        let mut out = tokio::io::stdout();
        tokio::io::copy(&mut read, &mut out)
            .await
            .map_err(|e| e.to_string())?;
        tokio::io::AsyncWriteExt::flush(&mut out)
            .await
            .map_err(|e| e.to_string())?;
        Ok(0)
    })
}

/// `ht2 config clone [DEVICE]`: replaces this computer's config with a clone of a
/// device's, the home daemon's by default, whose `origin` it then is. The config it
/// replaces is kept beside it.
fn config_clone(rest: &[String]) -> Result<i32, String> {
    use ht2_client::protocol::{Call, Group};
    let args = Args::parse(rest, &[])?;
    let device = match args.single()? {
        Some(name) => find_device(name)?,
        None => {
            let group: Group = daemon_call(Call::Group)?;
            let home = group.home.ok_or(
                "The group has no home daemon. Name the device, or set one with ht2 home DEVICE.",
            )?;
            find_device(&home)?
        }
    };
    let dir = config_dir()?;
    if git::text(&dir, &["status", "--porcelain"]).is_ok_and(|changes| !changes.is_empty()) {
        return Err(format!(
            "{} has uncommitted changes. Commit or remove them first.",
            dir.display()
        ));
    }
    // Git finds the helper on PATH: put this ht2, under that name, first.
    let data = data_dir()?;
    let bin = crate::terminal::app_bin(&data)
        .ok_or("Could not link git-remote-ht2 into the data folder.")?;
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .map_err(|e| e.to_string())?;
    let parent = dir.parent().ok_or("The config folder has no parent.")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let kept = dir.exists().then(|| {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        parent.join(format!("heffatron2000.before-clone-{stamp}"))
    });
    if let Some(kept) = &kept {
        std::fs::rename(&dir, kept).map_err(|e| e.to_string())?;
    }
    // By name, unless another device shares it.
    let unique = find_device(&device.name).is_ok_and(|named| named.key == device.key);
    let url = format!(
        "ht2://{}/config",
        if unique { &device.name } else { &device.key }
    );
    let cloned = git::command(parent)?
        .env("PATH", &path)
        .args(["clone", "-q", "--origin", "origin", &url])
        .arg(&dir)
        .status()
        .map_err(|e| format!("Could not run Git: {e}"));
    if !matches!(cloned, Ok(status) if status.success()) {
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(kept) = &kept {
            let _ = std::fs::rename(kept, &dir);
        }
        return Err(format!("Could not clone {url}; the config is unchanged."));
    }
    crate::config_repo::prepare(&dir)?;
    println!(
        "The config is now a clone of {}'s, with origin {url}.",
        device.name
    );
    if let Some(kept) = kept {
        println!("The config it replaced is in {}.", kept.display());
    }
    Ok(0)
}

/// `ht2 pair`, `ht2 unpair`, `ht2 devices` and `ht2 home`.
fn devices(command: &str, rest: &[String]) -> Result<i32, String> {
    use ht2_client::protocol::{Call, DeviceStatus, Member, PairingCode, Scope};
    match command {
        "pair" => {
            let args = Args::parse(rest, &[("scope", None, true)])?;
            if let Some(code) = args.single()? {
                let joined: Member = daemon_call(Call::Join { code: code.into() })?;
                println!(
                    "Joined the group of {}. See every device with ht2 devices.",
                    joined.name
                );
                return Ok(0);
            }
            let scope = match args.value("scope").as_deref() {
                None | Some("full") => Scope::Full,
                Some("chat") => Scope::Chat,
                Some("read") => Scope::Read,
                Some(other) => {
                    return Err(format!("Unknown scope {other}: use read, chat or full."))
                }
            };
            let made: PairingCode = daemon_call(Call::PairingCode { scope })?;
            // The QR code holds a link, which an iPhone or iPad's camera opens in the app.
            let link = format!("{}{}", crate::group::PAIR_LINK, made.code);
            if let Ok(qr) = qrcode::QrCode::new(link.as_bytes()) {
                let drawn = qr
                    .render::<qrcode::render::unicode::Dense1x2>()
                    .dark_color(qrcode::render::unicode::Dense1x2::Light)
                    .light_color(qrcode::render::unicode::Dense1x2::Dark)
                    .quiet_zone(true)
                    .build();
                println!("{drawn}");
            }
            println!(
                "Scan the code with an iPhone or iPad's camera, or on another computer run:\n\n  ht2 pair {}\n",
                made.code
            );
            println!(
                "The code works once, for {} minutes, and gives that device {} access to every device in this group.",
                made.expires_in_secs / 60,
                format!("{scope:?}").to_lowercase()
            );
            Ok(0)
        }
        "unpair" => {
            let name = Args::parse(rest, &[])?
                .single()?
                .ok_or("Name the device to remove: ht2 unpair DEVICE")?
                .to_string();
            let device = find_device(&name)?;
            let removed: Member = daemon_call(Call::Unpair { key: device.key })?;
            println!(
                "Removed {} from the group. Every member will refuse it.",
                removed.name
            );
            Ok(0)
        }
        "home" => {
            let name = Args::parse(rest, &[])?
                .single()?
                .ok_or("Name the device: ht2 home DEVICE")?
                .to_string();
            let device = find_device(&name)?;
            daemon_call::<Value>(Call::SetHome { key: device.key })?;
            println!("{} is now the group's home.", device.name);
            Ok(0)
        }
        _ => {
            let args = Args::parse(rest, &[("json", None, false)])?;
            args.single()?;
            let statuses: Vec<DeviceStatus> = daemon_call(Call::Devices)?;
            if args.has("json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&statuses).map_err(|e| e.to_string())?
                );
                return Ok(0);
            }
            for status in &statuses {
                let member = &status.member;
                let mut notes = Vec::new();
                if status.this {
                    notes.push("this device".to_string());
                }
                if status.home {
                    notes.push("home".to_string());
                }
                let kind = format!("{:?}", member.kind).to_lowercase();
                let scope = format!("{:?}", member.scope).to_lowercase();
                println!(
                    "{}{} ({kind}, {scope} access){}",
                    member.name,
                    if notes.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", notes.join(", "))
                    },
                    member
                        .address
                        .as_deref()
                        .map(|address| format!(" at {address}"))
                        .unwrap_or_default(),
                );
                match (&status.welcome, &status.error) {
                    (Some(welcome), _) => {
                        let can: Vec<String> = welcome
                            .capabilities
                            .iter()
                            .map(|capability| format!("{capability:?}").to_lowercase())
                            .collect();
                        println!(
                            "  online, version {}, config at {}, can run {}",
                            welcome.version.as_deref().unwrap_or("unknown"),
                            welcome
                                .config_commit
                                .as_deref()
                                .map_or("no commit", |commit| &commit[..commit.len().min(8)]),
                            can.join(", ")
                        );
                    }
                    (None, Some(error)) => println!("  unavailable: {error}"),
                    (None, None) => {
                        println!("  a client; it connects to daemons, so it is not checked")
                    }
                }
            }
            if statuses.len() <= 1 {
                println!("\nNo other devices yet. Pair one with ht2 pair.");
            }
            Ok(0)
        }
    }
}

/// Reports the daemon on this computer: its name, version and what it can do.
fn daemon_report(data_dir: &Path, report: impl Fn(Option<bool>, String)) {
    use ht2_client::{
        protocol::{Device, DeviceKind},
        transport::LocalSocket,
        Client,
    };
    let Ok(runtime) = tokio::runtime::Runtime::new() else {
        return;
    };
    let device = Device {
        id: "ht2".into(),
        name: "ht2".into(),
        kind: DeviceKind::Cli,
    };
    let address = LocalSocket::address(data_dir);
    match runtime.block_on(Client::connect(
        &LocalSocket,
        &address,
        device,
        vec![],
        None,
    )) {
        Ok(client) => {
            let names: Vec<String> = client
                .welcome
                .capabilities
                .iter()
                .map(|capability| format!("{capability:?}").to_lowercase())
                .collect();
            report(
                Some(true),
                format!(
                    "Daemon on {}: protocol {}, can run {}",
                    client.welcome.daemon.name,
                    client.welcome.protocol,
                    names.join(", ")
                ),
            );
        }
        Err(_) => report(
            None,
            "No daemon is running. Start one with ht2 daemon, or at login with ht2 daemon enable"
                .into(),
        ),
    }
}

/// `ht2 daemon stop`: asks the running daemon to stop its agents and shells and exit.
async fn stop_daemon(data_dir: &Path) -> Result<i32, String> {
    use ht2_client::{
        protocol::{Call, Device, DeviceKind},
        transport::LocalSocket,
        Client,
    };
    let device = Device {
        id: "ht2".into(),
        name: "ht2".into(),
        kind: DeviceKind::Cli,
    };
    let address = LocalSocket::address(data_dir);
    let Ok(client) = Client::connect(&LocalSocket, &address, device, vec![], None).await else {
        println!("No heffatron2000 daemon is running.");
        return Ok(0);
    };
    client.call(Call::Shutdown).await?;
    println!("Stopped the heffatron2000 daemon.");
    Ok(0)
}

/// Waits for Ctrl+C, or on Unix for the service manager's SIGTERM.
async fn stopped() {
    #[cfg(unix)]
    if let Ok(mut terminate) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn new(rest: &[String], cwd: &Path) -> Result<i32, String> {
    let args = Args::parse(
        rest,
        &[
            ("project", Some('p'), true),
            ("new-worktree", None, false),
            ("branch", Some('b'), true),
            ("agent", Some('a'), true),
            ("model", Some('m'), true),
            ("wait", Some('w'), false),
            ("background", None, false),
        ],
    )?;
    let folder = match args.value("project") {
        Some(path) => cwd.join(path),
        None => cwd.to_path_buf(),
    };
    let folder = std::fs::canonicalize(&folder)
        .map_err(|_| format!("{} does not exist.", folder.display()))?;
    let mut prompt = args.positional.join(" ");
    let from_stdin = prompt == "-";
    if from_stdin || (prompt.is_empty() && !std::io::stdin().is_terminal()) {
        prompt.clear();
        std::io::stdin()
            .read_to_string(&mut prompt)
            .map_err(|e| format!("Could not read the prompt from stdin: {e}"))?;
        if from_stdin && prompt.trim().is_empty() {
            return Err("The prompt from stdin is empty.".into());
        }
    }
    let background = args.has("background");
    // In the background the chat leaves this terminal alone and opens elsewhere.
    let terminal = app_terminal().filter(|_| !background);
    if args.has("wait") && (terminal.is_some() || prompt.trim().is_empty()) {
        return Err(
            "--wait needs a prompt, and works only outside heffatron2000's own terminals.".into(),
        );
    }
    let inside = terminal.is_some();
    let task = send(
        Request::Chat {
            folder: folder.to_string_lossy().into(),
            prompt,
            model: args.value("model"),
            agent: args.value("agent"),
            branch: args.value("branch"),
            new_worktree: args.has("new-worktree"),
            terminal,
            background,
        },
        background,
    )?;
    let id = task["id"].as_str().unwrap_or_default();
    // Inside the app this terminal is about to close, so there is nothing to print.
    if !inside {
        println!(
            "Started {} · {}\n  {}",
            short(id),
            task["title"].as_str().unwrap_or_default(),
            task["worktreePath"].as_str().unwrap_or_default()
        );
    }
    if args.has("wait") {
        return wait(id);
    }
    Ok(0)
}

fn browser(rest: &[String], cwd: &Path) -> Result<i32, String> {
    if matches!(
        rest.first().map(String::as_str),
        None | Some("help" | "-h" | "--help")
    ) {
        println!("{BROWSER_HELP}");
        return Ok(0);
    }
    let mut command = browser_command(rest, cwd)?;
    if let BrowserRequest::Eval { script, .. } = &mut command.request {
        if script == "-" {
            script.clear();
            std::io::stdin()
                .read_to_string(script)
                .map_err(|e| format!("Could not read the script from stdin: {e}"))?;
        }
    }
    let request = Request::Browser(command.request.clone());
    // Only open starts the app; without it running there are no tabs to act on.
    let reply = if matches!(command.request, BrowserRequest::Open { .. }) {
        send(request, true)?
    } else {
        ipc::call(&data_dir()?, &request).unwrap_or_else(|| {
            Err("heffatron2000 is not running, so it has no browser tabs. Start one with ht2 browser open ADDRESS.".into())
        })?
    };
    if command.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&reply).unwrap_or_default()
        );
        return Ok(0);
    }
    let text = |key: &str| reply[key].as_str().unwrap_or_default().to_owned();
    let tab = text("tab");
    match &command.request {
        BrowserRequest::List => {
            let tabs = reply.as_array().cloned().unwrap_or_default();
            if tabs.is_empty() {
                println!("No browser tabs are open.");
            }
            for page in tabs {
                let workspace = page["workspace"].as_str().unwrap_or_default();
                println!(
                    "{}{}  {}  {}{}",
                    short(page["tab"].as_str().unwrap_or_default()),
                    if page["current"] == true { "*" } else { " " },
                    page["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(
                        if page["loaded"] == true {
                            "(untitled)"
                        } else {
                            "(not loaded)"
                        }
                    ),
                    page["url"].as_str().unwrap_or_default(),
                    if workspace.is_empty() {
                        String::new()
                    } else {
                        format!("  [{workspace}]")
                    },
                );
            }
        }
        BrowserRequest::Open { .. } => {
            println!("Opened browser tab {} on {}", short(&tab), text("url"));
            if let Some(note) = reply["note"].as_str() {
                println!("{note}");
            }
        }
        BrowserRequest::Navigate { .. } => println!("{} · {}", text("title"), text("url")),
        BrowserRequest::Read { .. } => print_page(&reply),
        BrowserRequest::Click { .. } | BrowserRequest::Type { .. } => {
            println!(
                "{}
Now at {} · {}",
                text("done"),
                text("title"),
                text("url")
            )
        }
        BrowserRequest::Eval { .. } => match &reply["value"] {
            Value::String(value) => println!("{value}"),
            value => println!(
                "{}",
                serde_json::to_string_pretty(value).unwrap_or_default()
            ),
        },
        BrowserRequest::Screenshot { .. } => {
            let png = base64::engine::general_purpose::STANDARD
                .decode(text("png"))
                .map_err(|e| format!("Unreadable screenshot from heffatron2000: {e}"))?;
            let file = command
                .output
                .unwrap_or_else(|| cwd.join(format!("browser-{}.png", short(&tab))));
            std::fs::write(&file, png)
                .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
            println!("{}", file.display());
        }
    }
    Ok(0)
}

fn layout(command: &str, rest: &[String], cwd: &Path) -> Result<i32, String> {
    let (rest, device) = device_flag(rest)?;
    let rest = rest.as_slice();
    let sub = rest.first().map(String::as_str);
    let help = matches!(sub, Some("help" | "-h" | "--help"));
    if command == "layout" || help || (sub.is_none() && command != "actions") {
        println!("{LAYOUT_HELP}");
        return Ok(0);
    }
    if matches!(command, "workspace" | "workspaces") && matches!(sub, Some("ls" | "list")) {
        let args = Args::parse(&rest[1..], &[("json", None, false)])?;
        args.single()?
            .map_or(Ok(()), |_| Err("ls takes no arguments."))?;
        let layout = match &device {
            Some(device) => remote_call(device, ht2_client::protocol::Call::Layout)?,
            None => ipc::call(&data_dir()?, &Request::Layout).unwrap_or_else(|| {
                Err("heffatron2000 is not running, so it has no workspaces.".into())
            })?,
        };
        if args.has("json") {
            println!(
                "{}",
                serde_json::to_string_pretty(&layout).unwrap_or_default()
            );
        } else {
            print_layout(&layout);
        }
        return Ok(0);
    }
    let mut rest = rest.to_vec();
    // `ht2 actions` and `ht2 actions -` read the JSON from stdin.
    if command == "actions" && rest.iter().all(|arg| arg == "-" || arg.starts_with("--")) {
        rest.retain(|arg| arg != "-");
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| format!("Could not read the actions from stdin: {e}"))?;
        rest.push(text);
    }
    let mut parsed = actions_command(command, &rest, cwd)?;
    let tasks = history()?;
    for action in &mut parsed.actions {
        match action.open_mut() {
            // A thread by ID prefix or title, as ht2 resume takes it; on another device,
            // by its full ID.
            Some(Open::Chat(Chat::Thread(query)))
                if !query.starts_with('@') && device.is_none() =>
            {
                *query = select_thread(&tasks, Some(query), cwd)?.id.clone();
            }
            Some(Open::Chat(Chat::New(chat))) if chat.prompt.as_deref() == Some("-") => {
                let mut prompt = String::new();
                std::io::stdin()
                    .read_to_string(&mut prompt)
                    .map_err(|e| format!("Could not read the prompt from stdin: {e}"))?;
                chat.prompt = Some(prompt);
            }
            _ => {}
        }
    }
    let reply = match &device {
        // Checked there, as that device's window checks its own; then applied there.
        Some(device) => {
            use ht2_client::protocol::Call;
            let actions = serde_json::to_value(&parsed.actions).map_err(|e| e.to_string())?;
            let accepted = remote_call(
                device,
                Call::CheckActions {
                    actions,
                    folder: None,
                },
            )?;
            remote_call(device, Call::ApplyActions { actions: accepted })?
        }
        None => send(
            Request::Actions {
                actions: parsed.actions,
                folder: cwd.to_string_lossy().into(),
                terminal: app_terminal(),
            },
            true,
        )?,
    };
    let results: Vec<ActionResult> = serde_json::from_value(reply)
        .map_err(|e| format!("Unreadable reply from heffatron2000: {e}"))?;
    if parsed.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&results).unwrap_or_default()
        );
    } else {
        for result in &results {
            if result.ok {
                println!("{}", result.summary);
            } else {
                eprintln!("{}", result.summary);
            }
        }
    }
    Ok(if results.iter().all(|result| result.ok) {
        0
    } else {
        1
    })
}

/// Takes `--device NAME` out of `rest`: the device in the group to act on, or None for
/// this one.
fn device_flag(rest: &[String]) -> Result<(Vec<String>, Option<String>), String> {
    let mut kept = Vec::new();
    let mut device = None;
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        if arg == "--device" {
            device = Some(
                args.next()
                    .ok_or("--device needs a device's name.")?
                    .clone(),
            );
        } else if let Some(name) = arg.strip_prefix("--device=") {
            device = Some(name.to_string());
        } else {
            kept.push(arg.clone());
        }
    }
    Ok((kept, device))
}

/// Calls the daemon of the device in the group called `name`, over the network.
fn remote_call(name: &str, call: ht2_client::protocol::Call) -> Result<Value, String> {
    use ht2_client::{
        protocol::{Device, DeviceKind},
        tailnet::{Identity, Tailnet},
    };
    let device = find_device(name)?;
    let address = device.address.as_deref().ok_or_else(|| {
        format!(
            "{} is a client, not a daemon, so it has no workspaces.",
            device.name
        )
    })?;
    let address = format!("{}@{address}", device.key);
    let identity = Identity::load_or_create(&data_dir()?).map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let me = Device {
            id: "ht2".into(),
            name: "ht2".into(),
            kind: DeviceKind::Cli,
        };
        let transport = Tailnet::new(std::sync::Arc::new(identity));
        let client = ht2_client::Client::connect(&transport, &address, me, vec![], None)
            .await
            .map_err(|error| format!("Could not reach {}: {error}", device.name))?;
        let answer = client.call(call).await;
        client.close().await;
        answer
    })
}

/// What `ht2 workspace ls` shows: each workspace, its panes and their tabs.
fn print_layout(layout: &Value) {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let workspaces = list(&layout["workspaces"]);
    if workspaces.is_empty() {
        println!("No workspaces are open.");
    }
    for workspace in workspaces {
        let shown = layout["active"] == workspace["id"];
        println!(
            "{}{}  {}  {}",
            text(&workspace["id"]),
            if shown { "*" } else { " " },
            text(&workspace["name"]),
            text(&workspace["folder"])
        );
        for pane in list(&workspace["panes"]) {
            let focused = shown && layout["focusedPane"] == pane["id"];
            println!(
                "  pane {}{}  {}",
                text(&pane["id"]),
                if focused { "*" } else { " " },
                text(&pane["area"])
            );
            for tab in list(&pane["tabs"]) {
                let what = ["title", "url", "file", "cwd"]
                    .iter()
                    .map(|key| text(&tab[*key]))
                    .find(|value| !value.is_empty())
                    .unwrap_or_default();
                let thread = text(&tab["thread"]);
                println!(
                    "    tab {}{}  {}  {}{}",
                    text(&tab["id"]),
                    if tab["active"] == true { "*" } else { " " },
                    text(&tab["kind"]),
                    what,
                    if thread.is_empty() {
                        String::new()
                    } else {
                        format!("  (thread {})", short(&thread))
                    }
                );
            }
        }
    }
}

/// What `ht2 browser read` shows: the page's text, then its numbered elements.
fn print_page(page: &Value) {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    println!(
        "{}
{}
",
        text(&page["title"]),
        text(&page["url"])
    );
    println!("{}", text(&page["text"]).trim_end());
    if page["truncated"] == true {
        println!("… (the text goes on; read the rest with ht2 browser eval)");
    }
    let elements = page["elements"].as_array().cloned().unwrap_or_default();
    if elements.is_empty() {
        println!("\nNo interactive elements.");
        return;
    }
    println!("\nInteractive elements (click or type into them by number):");
    for element in &elements {
        let mut line = format!("[{}] {}", element["index"], text(&element["kind"]));
        let label = text(&element["label"]);
        if !label.is_empty() {
            line.push_str(&format!(" \"{label}\""));
        }
        for key in ["value", "href"] {
            let extra = text(&element[key]);
            if !extra.is_empty() {
                line.push_str(&format!(" {key}={extra}"));
            }
        }
        if element["disabled"] == true {
            line.push_str(" (disabled)");
        }
        println!("{line}");
    }
    if page["more"] == true {
        println!("… (more elements; narrow down with ht2 browser eval)");
    }
}

/// The app terminal this process runs in, when it runs in one.
fn app_terminal() -> Option<String> {
    std::env::var(crate::terminal::TERMINAL_ENV)
        .ok()
        .filter(|id| !id.trim().is_empty())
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

/// Starts `ht2 daemon` for `data_dir` in the background, detached from this process so
/// it outlives the app or terminal that started it. Its output goes to daemon.log there.
pub fn start_daemon(data_dir: &Path) -> Result<(), String> {
    let exe = std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    spawn_daemon(&exe, data_dir)
}

/// Starts `exe` as the daemon for `data_dir`, as [`start_daemon`] does.
fn spawn_daemon(exe: &Path, data_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir.join("daemon.log"))
        .map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command
        .args(["--cli", "daemon"])
        .env("HT2_DATA_DIR", data_dir)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    detach(&mut command);
    command
        .spawn()
        .map_err(|e| format!("Could not start the heffatron2000 daemon: {e}"))?;
    Ok(())
}

/// Lets `command` outlive this process, its terminal and Ctrl+C there.
fn detach(command: &mut Command) {
    #[cfg(unix)]
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(command, || {
            libc::setsid();
            Ok(())
        });
    }
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0000_0008 | 0x0000_0200);
}

/// Opens the desktop app, behind other windows when `background`.
pub fn launch(background: bool) -> Result<(), String> {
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
    detach(&mut command);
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
        "asking" => "Waiting for your answer",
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
                "asking" => {
                    println!(
                        "{} {} · {}",
                        short(&task.id),
                        status_label("asking"),
                        task.title
                    );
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
    daemon_report(&dir, report);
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
