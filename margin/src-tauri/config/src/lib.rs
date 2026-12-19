//! The user's Lua config: `~/.config/heffatron2000/init.lua` and anything it loads.
//! The app defines the `heffatron` API and runs init.lua; everything else, such as
//! which theme file is active, is up to the Lua code.
//!
//! Every device evaluates the same files, told where it runs by a [`Host`]: the daemon
//! keeps the agent settings and the jobs addressed to it, and a client keeps the theme,
//! keys, palette and status bar. After init.lua, `devices/<name>.lua` runs on the device
//! of that name only, and `local.lua`, which Git ignores, runs last on this machine.
use ht2_client::actions::AppAction;
use mlua::{
    ChunkMode, Function, HookTriggers, Lua, LuaOptions, RegistryKey, StdLib, Table,
    Value as LuaValue, VmState,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::SystemTime,
};

/// Where a config is evaluated.
#[derive(Clone)]
pub struct Host {
    pub device: DeviceInfo,
    /// The agent IDs `heffatron.agent` and `heffatron.executables` accept.
    pub agents: Vec<String>,
    /// Answers `heffatron.git` on the computer that owns the folders: the daemon itself,
    /// or for a client, a call to its daemon.
    pub git: GitLookup,
}

/// Answers a [`GitQuery`].
pub type GitLookup = Arc<dyn Fn(&GitQuery) -> Result<Value, String> + Send + Sync>;

/// `heffatron.device`: the device the config is running on.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    /// The computer's name, which jobs' `on` and `devices/<name>.lua` refer to.
    pub name: String,
    pub role: Role,
    /// "macos", "windows", "linux" or "ios".
    pub os: String,
    /// What it can do, such as "browser"; a headless daemon lists no screen features.
    pub capabilities: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Shows the daemon's state: keeps the theme, keys, palette and rendering.
    Client,
    /// Runs threads and jobs: keeps the agent settings and the jobs addressed to it.
    Daemon,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Client => "client",
            Role::Daemon => "daemon",
        }
    }
}

/// A `heffatron.git` question: `branches` or `worktrees` of the repository holding
/// `folder`, which is relative to `base`, the folder of the workspace on screen.
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct GitQuery {
    pub name: String,
    pub folder: String,
    pub base: Option<String>,
}

/// A device name that can be part of `devices/<name>.lua`.
fn file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// Colours the stylesheet derives from the others unless a theme sets them.
pub const OPTIONAL_COLORS: &[&str] = &[
    "canvas",
    "selection",
    "row-hover",
    "control-border",
    "island-border",
    "island-header",
    "hint",
    "hint_fg",
    "hint_border",
];
pub const COLORS: &[&str] = &[
    "bg",
    "panel",
    "code",
    "hover",
    "fg",
    "muted",
    "faint",
    "border",
    "accent",
    "green",
    "red",
    "warning",
    "focus",
    "input-focus",
    "syntax-keyword",
    "syntax-string",
    "syntax-number",
    "syntax-function",
    "syntax-comment",
    "canvas",
    "hint",
    "hint_fg",
    "hint_border",
    "selection",
    "row-hover",
    "control-border",
    "island-border",
    "island-header",
];
pub const TERMINAL: &[&str] = &[
    "background",
    "foreground",
    "cursor",
    "selectionBackground",
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightMagenta",
    "brightCyan",
    "brightWhite",
];
pub const ACTIONS: &[&str] = &[
    "next_workspace",
    "previous_workspace",
    "enter",
    "back",
    "pane_left",
    "pane_down",
    "pane_up",
    "pane_right",
    "move_pane_left",
    "move_pane_down",
    "move_pane_up",
    "move_pane_right",
    "split_left",
    "split_down",
    "split_up",
    "split_right",
    "previous_tab",
    "next_tab",
    "rename_tab",
    "chat_down",
    "chat_up",
    "chat_half_down",
    "chat_half_up",
    "chat_top",
    "chat_bottom",
    "chat_search",
    "chat_search_backward",
    "chat_next_match",
    "chat_previous_match",
    "chat_page_down",
    "chat_page_up",
    "chat_next_message",
    "chat_previous_message",
    "browser_down",
    "browser_up",
    "browser_left",
    "browser_right",
    "browser_half_down",
    "browser_half_up",
    "browser_page_down",
    "browser_page_up",
    "browser_top",
    "browser_bottom",
    "browser_back",
    "browser_forward",
    "browser_reload",
    "browser_address",
    "browser_copy_url",
    "browser_zoom_in",
    "browser_zoom_out",
    "browser_zoom_reset",
    "browser_search",
    "browser_search_backward",
    "browser_next_match",
    "browser_previous_match",
    "browser_hints",
    "prompt_send",
    "command_palette",
    "heff",
    "new_workspace",
    "new_tab",
    "new_terminal_tab",
    "new_chat_tab",
    "new_browser_tab",
    "close_tab",
    "list_down",
    "list_up",
    "open_split_right",
    "open_split_down",
    "open_new_workspace",
    "copy_message",
];
/// Corners notifications can stack in, such as Heff's approval requests.
pub const CORNERS: &[&str] = &["bottom-right", "bottom-left", "top-right", "top-left"];
/// The navigation modes a binding can apply in, by the letter `heffatron.keymap.set`
/// takes. PROMPT is `i`, as in Vim's insert mode, since `p` is PANES.
pub const MODES: &[(&str, &str)] = &[
    ("w", "WORKSPACES"),
    ("p", "PANES"),
    ("c", "CHAT"),
    ("t", "TERMINAL"),
    ("i", "PROMPT"),
    ("b", "BROWSER"),
    ("s", "SEARCH"),
    ("l", "LIST"),
];

/// One key binding: in one mode, a chord of keys in canonical Vim notation (such as
/// `["<C-s>", "h"]`) that runs a built-in action or a Lua function.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub mode: String,
    pub keys: Vec<String>,
    /// A built-in action's name; None when the binding runs a Lua function.
    pub action: Option<String>,
    /// The Lua function to run with [`Session::run_binding`].
    pub function: Option<u64>,
    pub desc: Option<String>,
}

/// What a Lua function asked of the window, in order: app actions, and built-in palette
/// commands from `heffatron.app.command`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recorded {
    pub actions: Vec<AppAction>,
    /// Each command with how many of `actions` came before it.
    pub commands: Vec<PaletteStep>,
    /// A question for the palette to ask once the actions and commands are done, from
    /// `heffatron.ui.input`, `.pick_path` or `.list`.
    pub ask: Option<Ask>,
    /// Text for the clipboard, from `heffatron.app.copy`; the last one wins.
    pub copy: Option<String>,
}

/// A palette step a Lua function asked for. The answer to an input or a path goes to
/// [`Session::answer`] with `callback`; a list's commands are listed with
/// [`Session::commands`] under `parent`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Ask {
    Input {
        prompt: String,
        placeholder: Option<String>,
        default: Option<String>,
        callback: u64,
    },
    PickPath {
        prompt: String,
        placeholder: Option<String>,
        default: Option<String>,
        /// Where relative paths start; None for the focused tab's folder.
        base: Option<String>,
        /// "dir" for folders only, "file" for files too.
        mode: String,
        callback: u64,
    },
    List {
        prompt: String,
        placeholder: Option<String>,
        parent: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteStep {
    pub after: usize,
    pub id: String,
}

/// What init.lua set. Anything unset keeps the app's default for `scheme`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub scheme: String,
    /// Default agent CLI for new threads; None uses the app default.
    pub agent: Option<String>,
    /// Default model for that agent; None uses the CLI's default.
    pub model: Option<String>,
    /// Executable paths by agent ID; a missing entry finds the CLI on PATH.
    pub executables: BTreeMap<String, String>,
    pub sidebar: String,
    /// Multiplies every font size in the app.
    pub font_scale: f64,
    pub colors: BTreeMap<String, String>,
    pub terminal: BTreeMap<String, String>,
    /// The built-in bindings with init.lua's changes, by mode, then keys.
    pub keymap: Vec<Binding>,
    /// False removes PANES mode: going down from a workspace or up from a widget skips it.
    pub panes_mode: bool,
    /// Milliseconds to wait for the next key of a chord; None waits until it comes.
    pub chord_timeout: Option<u64>,
    /// Heff's own agent and model; unset values fall back to `agent` and `model`.
    pub heff: HeffConfig,
    /// Font families put in front of the bundled ones.
    pub fonts: Fonts,
    /// The screen corner notifications stack in.
    pub notifications: String,
    /// Accept every approval request agents make, without asking.
    pub auto_approve: bool,
    /// How file edits in the chat show their diff: "inline" or "side-by-side".
    pub diff: String,
    /// Let the chat column fill its pane instead of capping it at a readable width.
    pub chat_full_width: bool,
    /// Multiplies every rounded corner's radius; 0 squares them.
    pub corner_scale: f64,
    /// Pixels between islands, and between an island and the window's edge.
    pub island_gap: f64,
    /// Islands and raised controls cast shadows.
    pub shadows: bool,
    /// The chat column's widest, in pixels; narrower panes shrink it.
    pub chat_width: f64,
    /// Line height of chat text, as a multiple of its size.
    pub chat_line_height: f64,
    /// Pixels between paragraphs, lists and code blocks in chat.
    pub chat_paragraph_spacing: f64,
    /// Height of each pane's tab bar, in pixels.
    pub tab_bar_height: f64,
    /// How tabs look: "pill" or "underline".
    pub tab_style: String,
    /// Tabs show their program's icon.
    pub tab_icons: bool,
    /// Width of each island's border in pixels; 0 hides it.
    pub island_border: f64,
    /// The focused island glows in the accent colour.
    pub focus_glow: bool,
    /// Multiplies every animation's duration; 0 turns animation off.
    pub motion_scale: f64,
    /// Multiplies the padding and spacing inside controls, cards and messages.
    pub density: f64,
    /// Show the status bar along the bottom of the window.
    pub status_bar: bool,
    /// Show the strip of tool window buttons beside the sidebar.
    pub tool_stripe: bool,
    /// macOS: blur the desktop through the window's canvas.
    pub vibrancy: bool,
    /// OpenType features for interface text, such as "ss01" or "-calt" to turn one off;
    /// None uses Inter's when the bundled interface font is in use.
    pub font_features: Option<Vec<String>>,
    /// How terminals draw their cursor and text.
    pub terminal_options: TerminalOptions,
    /// macOS: where the window buttons sit: "align", "band" or "inside".
    pub titlebar: String,
    /// With the "inside" layout, the sidebar button left of the first tab.
    pub titlebar_sidebar_button: bool,
    /// Tell the system when a chat finishes, fails or needs the user while it is not on screen.
    pub system_notifications: bool,
    /// Jobs from `heffatron.schedule.add`, run when they fall due.
    pub jobs: Vec<Job>,
    /// Built-in palette commands `heffatron.palette.remove` hid, by ID.
    pub palette_removed: Vec<String>,
}

/// A job from `heffatron.schedule.add`: its Lua function runs at set times of day, or
/// every so many minutes from midnight, on the days it names.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Job {
    pub name: String,
    /// Minutes after midnight it runs at, from `at`.
    pub times: Vec<u32>,
    /// Minutes between runs, counted from midnight, from `every`.
    pub every: Option<u32>,
    /// The days it runs on, Sunday first.
    pub days: [bool; 7],
    /// How it is written, such as "weekdays at 09:00", for the palette.
    pub summary: String,
    /// A run missed while the computer slept happens late, on waking; false skips it.
    pub catch_up: bool,
    /// The devices it runs on, by name, or "all".
    pub on: Vec<String>,
}

impl Job {
    /// Whether this job is addressed to the device named `device`.
    pub fn runs_on(&self, device: &str) -> bool {
        self.on
            .iter()
            .any(|name| name == "all" || name.eq_ignore_ascii_case(device))
    }
}

/// The jobs a reload scheduled, each with when it was scheduled as it is now: an
/// unchanged job keeps its time from `before`, and a new or changed one is from `now`,
/// so a reload never runs a job for a time that passed before it.
pub fn reschedule(
    before: &[(Job, chrono::NaiveDateTime)],
    jobs: &[Job],
    now: chrono::NaiveDateTime,
) -> Vec<(Job, chrono::NaiveDateTime)> {
    jobs.iter()
        .map(|job| {
            let since = before
                .iter()
                .find(|(old, _)| old == job)
                .map_or(now, |(_, since)| *since);
            (job.clone(), since)
        })
        .collect()
}

/// How far back a check looks for a missed run, such as after the computer slept.
const CATCH_UP_DAYS: i64 = 8;
/// How late a run of a job without `catch_up` may still happen: about one check.
const ON_TIME_SECONDS: i64 = 90;

/// The latest time `job` falls due after `after` and up to and including `until`, local
/// time. A job missed several times while the computer slept runs once, for the latest.
pub fn due(
    job: &Job,
    after: chrono::NaiveDateTime,
    until: chrono::NaiveDateTime,
) -> Option<chrono::NaiveDateTime> {
    use chrono::{Datelike, Duration, NaiveTime};
    if until <= after {
        return None;
    }
    let after = if job.catch_up {
        after.max(until - Duration::days(CATCH_UP_DAYS))
    } else {
        after.max(until - Duration::seconds(ON_TIME_SECONDS))
    };
    let minutes: Vec<u32> = match job.every {
        Some(step) if step > 0 => (0..24 * 60).step_by(step as usize).collect(),
        _ => job.times.clone(),
    };
    let mut day = until.date();
    while day >= after.date() {
        if job.days[day.weekday().num_days_from_sunday() as usize] {
            let latest = minutes
                .iter()
                .filter_map(|m| NaiveTime::from_hms_opt(m / 60, m % 60, 0))
                .map(|time| day.and_time(time))
                .filter(|at| *at > after && *at <= until)
                .max();
            if latest.is_some() {
                return latest;
            }
        }
        day = day.pred_opt()?;
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct HeffConfig {
    pub agent: Option<String>,
    pub model: Option<String>,
}

/// How terminals draw their cursor and text.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOptions {
    /// "block", "bar" or "underline".
    pub cursor: String,
    pub cursor_blink: bool,
    /// Row height as a multiple of the font's.
    pub line_height: f64,
    /// Pixels between the text and the terminal's edge.
    pub padding: f64,
    /// "normal", "bold" or a weight from 100 to 900.
    pub font_weight: String,
    /// Pixels; None follows the chat's text size.
    pub font_size: Option<f64>,
}

/// A font family name for each role; None uses the bundled fonts alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Fonts {
    /// Interface and chat text.
    pub ui: Option<String>,
    /// Code, paths and other monospaced text.
    pub mono: Option<String>,
    /// Terminals and saved terminal output.
    pub terminal: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub dir: String,
    pub config: Option<Config>,
    pub error: Option<String>,
}

const TEMPLATES: [(&str, &str); 14] = [
    ("init.lua", include_str!("../templates/init.lua")),
    ("keymap.lua", KEYMAP),
    (
        "themes/dark.lua",
        include_str!("../templates/themes/dark.lua"),
    ),
    (
        "themes/light.lua",
        include_str!("../templates/themes/light.lua"),
    ),
    (
        "themes/icecold.lua",
        include_str!("../templates/themes/icecold.lua"),
    ),
    (
        "themes/paper.lua",
        include_str!("../templates/themes/paper.lua"),
    ),
    (
        "themes/compact.lua",
        include_str!("../templates/themes/compact.lua"),
    ),
    (
        "themes/focus.lua",
        include_str!("../templates/themes/focus.lua"),
    ),
    (
        "themes/glass.lua",
        include_str!("../templates/themes/glass.lua"),
    ),
    (
        "themes/bubblegum.lua",
        include_str!("../templates/themes/bubblegum.lua"),
    ),
    (
        "themes/brutalist.lua",
        include_str!("../templates/themes/brutalist.lua"),
    ),
    (
        "themes/synthwave.lua",
        include_str!("../templates/themes/synthwave.lua"),
    ),
    (
        "themes/hacker.lua",
        include_str!("../templates/themes/hacker.lua"),
    ),
    (
        "themes/crayon.lua",
        include_str!("../templates/themes/crayon.lua"),
    ),
];

/// Example themes from `TEMPLATES` that an existing config also receives, once each:
/// the first run of a version that ships one writes it unless a file of that name exists.
pub const EXAMPLES: [&str; 9] = [
    "themes/paper.lua",
    "themes/compact.lua",
    "themes/focus.lua",
    "themes/glass.lua",
    "themes/bubblegum.lua",
    "themes/brutalist.lua",
    "themes/synthwave.lua",
    "themes/hacker.lua",
    "themes/crayon.lua",
];
/// Hidden file in the config folder listing, one per line, the examples already offered,
/// so one the user deleted is not written again.
pub const OFFERED_EXAMPLES: &str = ".offered-examples";

/// The starter keymap.lua: how to change the bindings, with examples.
pub const KEYMAP: &str = include_str!("../templates/keymaps/keymap.lua");
/// The built-in bindings, run before init.lua with the platform's command modifier.
const DEFAULT_KEYMAP: &str = include_str!("../templates/keymaps/defaults.lua");
/// The built-in status bar, workspace tooltip and chat card, run before init.lua.
pub const DEFAULT_UI: &str = include_str!("../templates/ui/defaults.lua");
/// The command modifier in Vim notation: Cmd on macOS, Ctrl everywhere else.
pub const MODIFIER: &str = if cfg!(target_os = "macos") { "D" } else { "C" };

/// Earlier versions of built-in files, replaced by the current template only while the
/// user's copy is still exactly what an older version wrote.
const PREVIOUS_THEMES: [(&str, &str); 6] = [
    (
        "keymap.lua",
        include_str!("../templates/keymaps/previous/mac.lua"),
    ),
    (
        "keymap.lua",
        include_str!("../templates/keymaps/previous/windows.lua"),
    ),
    (
        "keymap.lua",
        include_str!("../templates/keymaps/previous/mac-before-rename.lua"),
    ),
    (
        "keymap.lua",
        include_str!("../templates/keymaps/previous/windows-before-rename.lua"),
    ),
    (
        "themes/dark.lua",
        include_str!("../templates/themes/previous/dark.lua"),
    ),
    (
        "themes/light.lua",
        include_str!("../templates/themes/previous/light.lua"),
    ),
];

/// Creates the starter config when there is no init.lua, appending `extra` (such as
/// settings carried over from an older version) to it. Files the user changed are never
/// overwritten; unedited built-in themes are updated to their current colours, and an
/// existing config receives example themes it has not been offered yet.
pub fn ensure(dir: &Path, extra: &str) -> Result<(), String> {
    if dir.join("init.lua").exists() {
        upgrade_themes(dir);
        offer_examples(dir);
        return Ok(());
    }
    fs::create_dir_all(dir.join("themes")).map_err(|e| e.to_string())?;
    for (name, body) in TEMPLATES {
        let path = dir.join(name);
        if !path.exists() {
            let body = if name == "init.lua" {
                format!("{body}{extra}")
            } else {
                body.into()
            };
            fs::write(path, body).map_err(|e| e.to_string())?;
        }
    }
    // The folder is meant to be a Git repository shared by every device; local.lua is not.
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        fs::write(ignore, "local.lua\n").map_err(|e| e.to_string())?;
    }
    // Best effort: without the record, the examples are only offered again while missing.
    let _ = fs::write(dir.join(OFFERED_EXAMPLES), EXAMPLES.join("\n") + "\n");
    Ok(())
}

/// Writes each example theme not yet listed in `OFFERED_EXAMPLES`, unless a file of that
/// name exists, and lists it there so it is never written again.
fn offer_examples(dir: &Path) {
    let record = dir.join(OFFERED_EXAMPLES);
    let offered = fs::read_to_string(&record).unwrap_or_default();
    let offered: Vec<&str> = offered.lines().map(str::trim).collect();
    let new: Vec<&str> = EXAMPLES
        .into_iter()
        .filter(|name| !offered.contains(name))
        .collect();
    if new.is_empty() {
        return;
    }
    let _ = fs::create_dir_all(dir.join("themes"));
    for name in &new {
        let path = dir.join(name);
        let body = TEMPLATES.iter().find(|(file, _)| file == name);
        if let (false, Some((_, body))) = (path.exists(), body) {
            // Best effort: an example that cannot be written is simply not there.
            let _ = fs::write(path, body);
        }
    }
    let all: Vec<&str> = offered
        .into_iter()
        .filter(|name| !name.is_empty())
        .chain(new)
        .collect();
    let _ = fs::write(record, all.join("\n") + "\n");
}

fn upgrade_themes(dir: &Path) {
    for (name, previous) in PREVIOUS_THEMES {
        let path = dir.join(name);
        // Git checkouts and editors on Windows may have turned the newlines into CRLF.
        let unedited =
            fs::read_to_string(&path).is_ok_and(|body| body.replace("\r\n", "\n") == previous);
        let current = TEMPLATES.iter().find(|(file, _)| *file == name);
        if let (true, Some((_, body))) = (unedited, current) {
            // Best effort: a theme that cannot be updated keeps working as it is.
            let _ = fs::write(&path, body);
        }
    }
}

/// Creates the starter config if needed, then runs it.
pub fn read(dir: &Path, host: &Host) -> Loaded {
    let result = ensure(dir, "").and_then(|()| load(dir, host));
    Loaded {
        dir: dir.to_string_lossy().into(),
        error: result.as_ref().err().cloned(),
        config: result.ok(),
    }
}

const PRELUDE: &str = r##"
local load_file, colors_keys, terminal_keys, actions, parse_keys, dir, agents, app_call, app_names, modes, git_call, device = ...
local state = { scheme = "dark", sidebar = "left", font_scale = 1.1, colors = {}, terminal = {}, keymap = {}, keymap_functions = {}, executables = {}, palette = {}, palette_removed = {}, heff = {}, fonts = {}, notifications = "bottom-right", auto_approve = false, diff = "inline", chat_full_width = false, corner_scale = 1, island_gap = 10, shadows = true, chat_width = 820, chat_line_height = 1.5, chat_paragraph_spacing = 12, tab_bar_height = 40, tab_style = "pill", tab_icons = true, island_border = 1, focus_glow = true, motion_scale = 1, density = 1, status_bar = true, tool_stripe = true, vibrancy = false, terminal_options = {}, system_notifications = true, schedule = {}, panes_mode = true, statusbar = { left = {}, right = {} }, titlebar = { layout = "align", sidebar_button = true, left = {}, center = {}, right = {} }, sidebar_header = { left = {}, right = {} }, ui = {}, asks = { next = 0, fns = {} } }
-- One font family name per role; the bundled fonts stay behind it as fallbacks.
local font_fields = { ui = true, mono = true, terminal = true }
local function set_font(key, value, level)
  if not font_fields[key] then error(("unknown heffatron.fonts field %q: use ui, mono or terminal"):format(tostring(key)), level + 1) end
  if value ~= nil then
    local name = type(value) == "string" and value:match("^%s*(.-)%s*$")
    if not name or name == "" or name:find("[\"'\\,;{}%c]") then
      error(("heffatron.fonts.%s must be one font's name, such as \"Fira Code\", or nil"):format(key), level + 1)
    end
    value = name
  end
  state.fonts[key] = value
end
-- Terminal options start from these defaults on every run.
local terminal_option_defaults = { cursor = "block", cursor_blink = true, line_height = 1, padding = 8, font_weight = "normal" }
local terminal_option_fields = {
  cursor = function(v) return v == "block" or v == "bar" or v == "underline", '"block", "bar" or "underline"' end,
  cursor_blink = function(v) return type(v) == "boolean", "true or false" end,
  line_height = function(v) return type(v) == "number" and v >= 1 and v <= 2, "a number from 1 to 2" end,
  padding = function(v) return type(v) == "number" and v >= 0 and v <= 32, "a number of pixels from 0 to 32" end,
  font_weight = function(v)
    return v == "normal" or v == "bold" or (math.type(v) == "integer" and v >= 100 and v <= 900 and v % 100 == 0),
      '"normal", "bold" or a weight from 100 to 900 in hundreds'
  end,
  font_size = function(v) return v == nil or (type(v) == "number" and v >= 6 and v <= 40), "a number of pixels from 6 to 40, or nil to match chat text" end,
}
local function set_terminal_option(key, value, level)
  local check = terminal_option_fields[key]
  if not check then
    error(("unknown heffatron.terminal_options field %q: use cursor, cursor_blink, line_height, padding, font_weight or font_size"):format(tostring(key)), level + 1)
  end
  local ok, expected = check(value)
  if not ok then error(("heffatron.terminal_options.%s must be %s"):format(key, expected), level + 1) end
  if key == "font_weight" then value = tostring(value) end
  state.terminal_options[key] = value
end
for key, value in pairs(terminal_option_defaults) do set_terminal_option(key, value, 1) end
local heff_fields = {
  agent = function(v) return v == nil or agents[v], "an agent ID or nil" end,
  model = function(v) return v == nil or (type(v) == "string" and v ~= ""), "a model name or nil" end,
}
local function set_heff(key, value, level)
  local check = heff_fields[key]
  if not check then error(("unknown heffatron.heff field %q: use agent or model"):format(tostring(key)), level + 1) end
  local ok, expected = check(value)
  if not ok then error(("heffatron.heff.%s must be %s"):format(key, expected), level + 1) end
  state.heff[key] = value
end

local function palette(name, keys, store)
  return setmetatable({}, {
    __index = function(_, key) return store[key] end,
    __newindex = function(_, key, value)
      if not keys[key] then error(("unknown heffatron.%s name %q"):format(name, tostring(key)), 2) end
      if type(value) ~= "string" or not value:match("^#%x%x%x%x%x%x$") then
        error(("heffatron.%s.%s must be a colour such as \"#82aaff\", not %s"):format(name, key, tostring(value)), 2)
      end
      store[key] = value:lower()
    end,
  })
end

local api = {
  colors = palette("colors", colors_keys, state.colors),
  terminal = palette("terminal", terminal_keys, state.terminal),
  keymap = {},
  config_dir = dir,
  executables = setmetatable({}, {
    __index = function(_, key) return state.executables[key] end,
    __newindex = function(_, key, value)
      if not agents[key] then error(("unknown agent %q in heffatron.executables"):format(tostring(key)), 2) end
      if type(value) ~= "string" or value == "" then error(("heffatron.executables.%s must be a path"):format(key), 2) end
      state.executables[key] = value
    end,
  }),
  heff = setmetatable({}, {
    __index = function(_, key) return state.heff[key] end,
    __newindex = function(_, key, value) set_heff(key, value, 2) end,
  }),
  fonts = setmetatable({}, {
    __index = function(_, key) return state.fonts[key] end,
    __newindex = function(_, key, value) set_font(key, value, 2) end,
  }),
  terminal_options = setmetatable({}, {
    __index = function(_, key) return state.terminal_options[key] end,
    __newindex = function(_, key, value) set_terminal_option(key, value, 2) end,
  }),
}
-- Palette commands: { title, description?, run? | children? }, where children is a list
-- of commands or a function returning one, called when the user opens that level.
local check_list
local fields = { title = true, description = true, run = true, children = true }
local function check_spec(spec, depth)
  if type(spec) ~= "table" then
    return "a palette command must be a table such as { title = \"Name\", run = function() end }"
  end
  for key in pairs(spec) do
    if not fields[key] then return ("unknown palette command field %q"):format(tostring(key)) end
  end
  if type(spec.title) ~= "string" or not spec.title:match("%S") then return "a palette command needs a title" end
  local name = ("palette command %q"):format(spec.title)
  if spec.description ~= nil and type(spec.description) ~= "string" then
    return name .. ": description must be a string"
  end
  if spec.run ~= nil and spec.children ~= nil then return name .. " has both run and children; give it one" end
  if spec.run == nil and spec.children == nil then return name .. " needs run or children" end
  if spec.run ~= nil and type(spec.run) ~= "function" then return name .. ": run must be a function" end
  if type(spec.children) == "table" then
    if depth >= 16 then return name .. ": children are nested too deeply" end
    return check_list(spec.children, depth + 1, name)
  elseif spec.children ~= nil and type(spec.children) ~= "function" then
    return name .. ": children must be a list of commands or a function returning one"
  end
end
function check_list(list, depth, owner)
  if type(list) ~= "table" then return owner .. ": children must be a list of commands" end
  local count = #list
  if count > 1000 then return owner .. " has more than 1000 children" end
  for key in pairs(list) do
    if math.type(key) ~= "integer" or key < 1 or key > count then
      return owner .. ": children must be a list of commands, such as { { title = \"A\", run = f } }"
    end
  end
  for i = 1, count do
    local problem = check_spec(list[i], depth)
    if problem then return problem end
  end
end
api.palette = {}
function api.palette.add(spec)
  local problem = check_spec(spec, 1)
  if problem then error("heffatron.palette.add: " .. problem, 2) end
  if #state.palette >= 500 then error("heffatron.palette.add: at most 500 top-level commands", 2) end
  state.palette[#state.palette + 1] = spec
end
-- Hides a built-in command from the palette by its ID; heffatron.app.command still runs it.
-- The window owns the built-in commands, so an ID it does not have hides nothing.
function api.palette.remove(id)
  if type(id) ~= "string" or not id:match("^[%w._-]+$") then
    error(("heffatron.palette.remove: %q is not a palette command ID, such as \"tab.file\""):format(tostring(id)), 2)
  end
  state.palette_removed[id] = true
end

-- Scheduled jobs: a function run at set times of day, or every so many minutes counted
-- from midnight, on the days given, while the app is open.
local day_list = { "sun", "mon", "tue", "wed", "thu", "fri", "sat" }
local day_index = {}
for i, name in ipairs(day_list) do day_index[name] = i end
local day_sets = {
  daily = { true, true, true, true, true, true, true },
  weekdays = { false, true, true, true, true, true, false },
  weekends = { true, false, false, false, false, false, true },
}
local job_fields = { name = true, at = true, every = true, days = true, run = true, catch_up = true, on = true }
local function clock(text)
  if type(text) ~= "string" then return nil end
  local h, m = text:match("^(%d%d?):(%d%d)$")
  h, m = tonumber(h), tonumber(m)
  if not h or h > 23 or m > 59 then return nil end
  return h * 60 + m
end
api.device = device
api.schedule = {}
function api.schedule.add(spec)
  local function fail(problem) error("heffatron.schedule.add: " .. problem, 3) end
  if type(spec) ~= "table" then fail('takes a table such as { name = "Standup", at = "09:00", run = function() end }') end
  for key in pairs(spec) do
    if not job_fields[key] then fail(("unknown field %q: use name, on, at, every, days, catch_up or run"):format(tostring(key))) end
  end
  if type(spec.name) ~= "string" or not spec.name:match("%S") then fail("a job needs a name") end
  local name = ("job %q"):format(spec.name)
  for _, job in ipairs(state.schedule) do
    if job.name == spec.name then fail(name .. " is already scheduled; give each job its own name") end
  end
  if type(spec.run) ~= "function" then fail(name .. ": run must be a function") end
  local on = type(spec.on) == "table" and spec.on or { spec.on }
  local valid = spec.on ~= nil and #on > 0
  for _, device in ipairs(on) do
    if type(device) ~= "string" or not device:match("%S") then valid = false end
  end
  if not valid then
    fail(name .. ' needs on: the device it runs on, such as "' .. device.name .. '", a list of them, or "all"')
  end
  if (spec.at == nil) == (spec.every == nil) then
    fail(name .. ' needs at, such as "09:00" or { "09:00", "17:30" }, or every, such as "15m" or "2h"; give it one')
  end
  if spec.catch_up ~= nil and type(spec.catch_up) ~= "boolean" then fail(name .. ": catch_up must be true or false") end
  local job = { name = spec.name, times = {}, run = spec.run, catch_up = spec.catch_up ~= false, on = { table.unpack(on) } }
  local when
  if spec.at ~= nil then
    local list = type(spec.at) == "table" and spec.at or { spec.at }
    if #list == 0 then fail(name .. ": at needs a time") end
    for _, text in ipairs(list) do
      local minutes = clock(text)
      if not minutes then fail(name .. (": at must be a time such as \"09:00\", not %s"):format(tostring(text))) end
      job.times[#job.times + 1] = minutes
    end
    when = "at " .. table.concat(type(spec.at) == "table" and spec.at or { spec.at }, ", ")
  else
    local count, unit
    if type(spec.every) == "string" then count, unit = spec.every:match("^(%d+)([mh])$") end
    local minutes = tonumber(count) and tonumber(count) * (unit == "h" and 60 or 1)
    if not minutes or minutes < 1 or minutes > 24 * 60 then
      fail(name .. (': every must be minutes or hours up to a day, such as "15m" or "2h", not %s'):format(tostring(spec.every)))
    end
    job.every = minutes
    when = "every " .. spec.every
  end
  local days = spec.days or "daily"
  if type(days) == "string" and day_sets[days] then
    job.days = { table.unpack(day_sets[days]) }
    if days ~= "daily" then when = days .. " " .. when end
  elseif type(days) == "string" or type(days) == "table" then
    local list = type(days) == "table" and days or { days }
    job.days = { false, false, false, false, false, false, false }
    for _, day in ipairs(list) do
      local index = type(day) == "string" and day_index[day:lower():sub(1, 3)]
      if not index then fail(name .. (': days must be "daily", "weekdays", "weekends" or a list such as { "mon", "fri" }, not %s'):format(tostring(day))) end
      job.days[index] = true
    end
    if #list == 0 then fail(name .. ": days names no day") end
    when = table.concat(list, ", ") .. " " .. when
  else
    fail(name .. ': days must be "daily", "weekdays", "weekends" or a list such as { "mon", "fri" }')
  end
  job.summary = when
  state.schedule[#state.schedule + 1] = job
end

-- heffatron.app.<action>{...} asks the window for a change, as app-actions blocks do.
-- They work while a palette command runs, or lists its children.
local app = {}
for name in pairs(app_names) do
  app[name] = function(args)
    local ok, result = app_call(name, args)
    if not ok then error(("heffatron.app.%s: %s"):format(name, result), 2) end
    return result
  end
end
api.app = setmetatable({}, {
  __index = app,
  __newindex = function() error("heffatron.app cannot be changed", 2) end,
})

-- Read-only Git lookups for palette commands and key bindings.
api.git = {}
for _, name in ipairs({ "branches", "worktrees" }) do
  api.git[name] = function(folder)
    local ok, result = git_call(name, folder)
    if not ok then error(("heffatron.git.%s: %s"):format(name, result), 2) end
    return result
  end
end

-- The status bar and the title band: lists of segments, or functions of the window's
-- state returning one, for each side.
local bar_sides = {
  statusbar = { names = "left or right", left = true, right = true },
  titlebar = { names = "layout, sidebar_button, left, center or right", left = true, center = true, right = true },
  sidebar_header = { names = "left or right", left = true, right = true },
}
local titlebar_layouts = { align = true, band = true, inside = true }
local function check_bar(bar, key, value, level)
  if bar == "titlebar" and key == "layout" then
    if not titlebar_layouts[value] then
      error('heffatron.titlebar.layout must be "align", "band" or "inside"', level + 1)
    end
    return
  end
  if bar == "titlebar" and key == "sidebar_button" then
    if type(value) ~= "boolean" then error("heffatron.titlebar.sidebar_button must be true or false", level + 1) end
    return
  end
  if not bar_sides[bar][key] then
    error(("unknown heffatron.%s side %q: use %s"):format(bar, tostring(key), bar_sides[bar].names), level + 1)
  end
  if type(value) ~= "table" then
    error(("heffatron.%s.%s must be a list of segments or functions, such as { heffatron.ui.defaults.mode }"):format(bar, key), level + 1)
  end
end
for bar in pairs(bar_sides) do
  api[bar] = setmetatable({}, {
    __index = function(_, key) return state[bar][key] end,
    __newindex = function(_, key, value)
      check_bar(bar, key, value, 2)
      state[bar][key] = value
    end,
  })
end

-- heffatron.ui: the workspace tooltip and chat card, and palette steps that ask for
-- something and call a function with the answer.
local ui_functions = { workspace_tooltip = true, chat_card = true, workspace_row = true }
local ui = { defaults = {} }
local function check_ask(name, spec, allowed, level)
  if type(spec) ~= "table" then
    error(("heffatron.ui.%s takes a table such as { prompt = \"Name\" }"):format(name), level + 1)
  end
  for key in pairs(spec) do
    if not allowed[key] then error(("heffatron.ui.%s: unknown field %q"):format(name, tostring(key)), level + 1) end
  end
  if type(spec.prompt) ~= "string" or not spec.prompt:match("%S") then
    error(("heffatron.ui.%s needs a prompt"):format(name), level + 1)
  end
  for key in pairs(allowed) do
    if key ~= "children" and spec[key] ~= nil and type(spec[key]) ~= "string" then
      error(("heffatron.ui.%s: %s must be a string"):format(name, key), level + 1)
    end
  end
end
local function ask(name, request, answer, level)
  local asks = state.asks
  asks.next = asks.next + 1
  request.kind = name
  request.callback = asks.next
  local ok, result = app_call("ask", request)
  if not ok then error(("heffatron.ui.%s: %s"):format(name, result), level + 1) end
  asks.fns[asks.next] = answer
end
local function check_answer(name, fn, what, level)
  if type(fn) ~= "function" then
    error(("heffatron.ui.%s needs a function to call with %s, as in heffatron.ui.%s({ prompt = \"…\" }, function(answer) … end)"):format(name, what, name), level + 1)
  end
end
function ui.input(spec, fn)
  check_ask("input", spec, { prompt = true, placeholder = true, default = true }, 2)
  check_answer("input", fn, "the text", 2)
  ask("input", { prompt = spec.prompt, placeholder = spec.placeholder, default = spec.default }, fn, 2)
end
function ui.pick_path(spec, fn)
  check_ask("pick_path", spec, { prompt = true, placeholder = true, default = true, base = true, mode = true }, 2)
  if spec.mode ~= nil and spec.mode ~= "dir" and spec.mode ~= "file" then
    error('heffatron.ui.pick_path: mode must be "dir" or "file"', 2)
  end
  check_answer("pick_path", fn, "the path", 2)
  ask("pick_path", { prompt = spec.prompt, placeholder = spec.placeholder, default = spec.default, base = spec.base, mode = spec.mode or "dir" }, fn, 2)
end
function ui.list(spec)
  check_ask("list", spec, { prompt = true, placeholder = true, children = true }, 2)
  local command = { title = spec.prompt, children = spec.children }
  local problem = check_spec(command, 1)
  if problem then error("heffatron.ui.list: " .. problem, 2) end
  ask("list", { prompt = spec.prompt, placeholder = spec.placeholder }, command, 2)
end
-- Builders: each method sets one field of the table it returns, which is a part, row,
-- card or menu as the table form writes it, so both forms mix freely.
local function builder(methods)
  local meta = { __index = methods }
  return function(fields) return setmetatable(fields, meta) end
end
local function setter(key, default)
  return function(self, value)
    if value == nil then value = default end
    self[key] = value
    return self
  end
end
local shared = {
  tooltip = setter("tooltip"),
  on_click = setter("on_click"),
  menu = setter("menu"),
  link = setter("link"),
  thread = setter("thread"),
  style = setter("style"),
}
local part_methods, row_methods = {}, {}
for name, set in pairs(shared) do part_methods[name], row_methods[name] = set, set end
for _, key in ipairs({ "text", "icon", "fg", "bg" }) do part_methods[key] = setter(key) end
for _, key in ipairs({ "bold", "small", "grow" }) do part_methods[key] = setter(key, true) end
for _, key in ipairs({ "indent", "separator" }) do row_methods[key] = setter(key, true) end
-- A part's own parts, run together after its text.
function part_methods:add(...)
  self.parts = self.parts or {}
  for i = 1, select("#", ...) do self.parts[#self.parts + 1] = (select(i, ...)) end
  return self
end
function row_methods:add(...)
  for i = 1, select("#", ...) do self[#self + 1] = (select(i, ...)) end
  return self
end
local new_part, new_row = builder(part_methods), builder(row_methods)
function ui.part(text) return new_part({ text = text }) end
function ui.row(...) return new_row({}):add(...) end

-- A card's rows; separator() puts a line above the next row added.
local separate = setmetatable({}, { __mode = "k" })
local card_methods = {}
function card_methods:row(row)
  if separate[self] then
    -- A lone part becomes a row of one, since only rows have a line above them.
    if type(row) ~= "table" or #row == 0 then row = ui.row(row) end
    row.separator = true
  end
  separate[self] = nil
  self[#self + 1] = row
  return self
end
function card_methods:rows(list)
  for _, row in ipairs(list) do self:row(row) end
  return self
end
function card_methods:heading(...)
  return self:row(ui.row(...):style("heading"))
end
function card_methods:separator()
  separate[self] = true
  return self
end
local new_card = builder(card_methods)
function ui.card(rows) return new_card({}):rows(rows or {}) end

-- A right-click menu, as palette commands are written: { title, run } items, submenus
-- with children, and "separator".
local menu_methods = {}
local function menu_item(item, opts, level)
  if opts ~= nil and type(opts) ~= "table" then error("the options must be a table such as { enabled = false }", level + 1) end
  for key, value in pairs(opts or {}) do
    if key ~= "enabled" and key ~= "checked" then error(("unknown menu option %q: use enabled or checked"):format(tostring(key)), level + 1) end
    item[key] = value
  end
  return item
end
function menu_methods:item(title, run, opts)
  self[#self + 1] = menu_item({ title = title, run = run }, opts, 2)
  return self
end
function menu_methods:submenu(title, children, opts)
  self[#self + 1] = menu_item({ title = title, children = children }, opts, 2)
  return self
end
function menu_methods:separator()
  self[#self + 1] = "separator"
  return self
end
local new_menu = builder(menu_methods)
function ui.menu(items)
  local menu = new_menu({})
  for _, item in ipairs(items or {}) do menu[#menu + 1] = item end
  return menu
end

api.ui = setmetatable({}, {
  __index = function(_, key)
    if ui_functions[key] then return state.ui[key] end
    return ui[key]
  end,
  __newindex = function(_, key, value)
    if not ui_functions[key] then error(("heffatron.ui.%s cannot be set"):format(tostring(key)), 2) end
    if type(value) ~= "function" then
      error(("heffatron.ui.%s must be a function returning rows, such as heffatron.ui.defaults.%s"):format(key, key), 2)
    end
    state.ui[key] = value
  end,
})

local scalars = {
  scheme = function(v) return v == "dark" or v == "light", '"dark" or "light"' end,
  sidebar = function(v) return v == "left" or v == "right", '"left" or "right"' end,
  font_scale = function(v) return type(v) == "number" and v >= 0.5 and v <= 2, "a number from 0.5 to 2" end,
  agent = function(v) return v == nil or agents[v], "an agent ID or nil" end,
  model = function(v) return v == nil or (type(v) == "string" and v ~= ""), "a model name or nil" end,
  notifications = function(v)
    return v == "bottom-right" or v == "bottom-left" or v == "top-right" or v == "top-left",
      '"bottom-right", "bottom-left", "top-right" or "top-left"'
  end,
  auto_approve = function(v) return type(v) == "boolean", "true or false" end,
  diff = function(v) return v == "inline" or v == "side-by-side", '"inline" or "side-by-side"' end,
  chat_full_width = function(v) return type(v) == "boolean", "true or false" end,
  corner_scale = function(v) return type(v) == "number" and v >= 0 and v <= 3, "a number from 0 (square) to 3" end,
  island_gap = function(v) return type(v) == "number" and v >= 0 and v <= 40, "a number of pixels from 0 to 40" end,
  shadows = function(v) return type(v) == "boolean", "true or false" end,
  chat_width = function(v) return type(v) == "number" and v >= 320 and v <= 4000, "a number of pixels from 320 to 4000" end,
  chat_line_height = function(v) return type(v) == "number" and v >= 1 and v <= 2.5, "a number from 1 to 2.5" end,
  chat_paragraph_spacing = function(v) return type(v) == "number" and v >= 0 and v <= 48, "a number of pixels from 0 to 48" end,
  tab_bar_height = function(v) return type(v) == "number" and v >= 32 and v <= 64, "a number of pixels from 32 to 64" end,
  tab_style = function(v) return v == "pill" or v == "underline", '"pill" or "underline"' end,
  tab_icons = function(v) return type(v) == "boolean", "true or false" end,
  island_border = function(v) return type(v) == "number" and v >= 0 and v <= 4, "a number of pixels from 0 to 4" end,
  focus_glow = function(v) return type(v) == "boolean", "true or false" end,
  motion_scale = function(v) return type(v) == "number" and v >= 0 and v <= 3, "a number from 0 (no animation) to 3" end,
  density = function(v) return type(v) == "number" and v >= 0.5 and v <= 2, "a number from 0.5 to 2" end,
  status_bar = function(v) return type(v) == "boolean", "true or false" end,
  tool_stripe = function(v) return type(v) == "boolean", "true or false" end,
  vibrancy = function(v) return type(v) == "boolean", "true or false" end,
  font_features = function(v)
    local expected = 'a list of OpenType feature tags such as { "ss01", "zero", "-calt" }, or nil'
    if v == nil then return true end
    if type(v) ~= "table" then return false, expected end
    local count = 0
    for _ in pairs(v) do count = count + 1 end
    for i = 1, count do
      if type(v[i]) ~= "string" or not v[i]:match("^%-?%w%w%w%w$") then return false, expected end
    end
    return true
  end,
  system_notifications = function(v) return type(v) == "boolean", "true or false" end,
  panes_mode = function(v) return type(v) == "boolean", "true or false" end,
  chord_timeout = function(v)
    return v == nil or (math.type(v) == "integer" and v >= 1 and v <= 60000), "a number of milliseconds from 1 to 60000, or nil to wait for ever"
  end,
}

-- Key bindings: in each mode, a tree of chords. Only whole chords run something, so no
-- chord may be the start of another in the same mode.
local mode_letters, mode_names = {}, {}
for i, pair in ipairs(modes) do
  mode_letters[i] = pair[1]
  mode_names[pair[1]] = pair[2]
  state.keymap[pair[1]] = {}
end
local mode_help = 'a mode letter (w p c t i b s l), a list of them, or "" for every mode'
local function resolve_modes(mode, level)
  if mode == nil or mode == "" then return mode_letters end
  local list = {}
  if type(mode) == "string" then
    for letter in mode:gmatch(".") do list[#list + 1] = letter end
  elseif type(mode) == "table" then
    for _, letter in ipairs(mode) do list[#list + 1] = letter end
    if #list == 0 then return mode_letters end
  else
    error(("the mode must be %s"):format(mode_help), level + 1)
  end
  for _, letter in ipairs(list) do
    if not mode_names[letter] then
      error(("unknown mode %q: use %s"):format(tostring(letter), mode_help), level + 1)
    end
  end
  return list
end
local function keys_of(lhs, level)
  if type(lhs) ~= "string" then error("the keys must be a string such as \"<C-s>h\"", level + 1) end
  local keys, problem = parse_keys(lhs)
  if not keys then error(("invalid keys %q: %s"):format(lhs, problem), level + 1) end
  return keys, table.concat(keys)
end
local function starts(long, short)
  for i = 1, #short do
    if long[i] ~= short[i] then return false end
  end
  return true
end
local opt_fields = { desc = true }
function api.keymap.set(mode, lhs, rhs, opts)
  if type(mode) == "string" and actions[mode] and type(lhs) == "string" and rhs == nil then
    error(("heffatron.keymap.set takes a mode, the keys and the action, such as heffatron.keymap.set(\"p\", \"h\", \"pane_left\"); for %s use heffatron.keymap.set(mode, keys, %q)"):format(mode, mode), 2)
  end
  local list = resolve_modes(mode, 2)
  local keys, lhs_key = keys_of(lhs, 2)
  if type(rhs) == "string" then
    if not actions[rhs] then error(("unknown keymap action %q"):format(rhs), 2) end
  elseif type(rhs) ~= "function" then
    error(("%s needs an action name or a function to run"):format(lhs), 2)
  end
  if opts ~= nil and type(opts) ~= "table" then error("the options must be a table such as { desc = \"...\" }", 2) end
  for key in pairs(opts or {}) do
    if not opt_fields[key] then error(("unknown keymap option %q: use desc"):format(tostring(key)), 2) end
  end
  local desc = opts and opts.desc
  if desc ~= nil and type(desc) ~= "string" then error("desc must be a string", 2) end
  for _, letter in ipairs(list) do
    for other, binding in pairs(state.keymap[letter]) do
      if other ~= lhs_key and (starts(binding.keys, keys) or starts(keys, binding.keys)) then
        local short, long = other, lhs_key
        if #binding.keys > #keys then short, long = lhs_key, other end
        error(("%s in %s mode: %q is the start of %q, and only whole chords can run something; remove %q first with heffatron.keymap.del(%q, %q)"):format(
          lhs, mode_names[letter], short, long, other, letter, other), 2)
      end
    end
  end
  local entry = { keys = keys, action = type(rhs) == "string" and rhs or nil, desc = desc }
  if type(rhs) == "function" then
    state.keymap_functions[#state.keymap_functions + 1] = rhs
    entry["function"] = #state.keymap_functions
  end
  for _, letter in ipairs(list) do state.keymap[letter][lhs_key] = entry end
end
function api.keymap.del(mode, lhs)
  local list = resolve_modes(mode, 2)
  local _, lhs_key = keys_of(lhs, 2)
  local found = false
  for _, letter in ipairs(list) do
    if state.keymap[letter][lhs_key] then found = true end
    state.keymap[letter][lhs_key] = nil
  end
  if not found then error(("no binding for %q to delete"):format(lhs), 2) end
end

heffatron = setmetatable({}, {
  __index = function(_, key)
    if scalars[key] then return state[key] end
    return api[key]
  end,
  __newindex = function(_, key, value)
    if bar_sides[key] then
      if type(value) ~= "table" then error(("heffatron.%s must be a table such as { left = { … }, right = { … } }"):format(key), 2) end
      for side in pairs(value) do check_bar(key, side, value[side], 2) end
      local fresh = { left = value.left or {}, right = value.right or {} }
      if key == "titlebar" then
        fresh.center = value.center or {}
        fresh.layout = value.layout or "align"
        fresh.sidebar_button = value.sidebar_button ~= false
      end
      state[key] = fresh
      return
    end
    if key == "heff" then
      if type(value) ~= "table" then error('heffatron.heff must be a table such as { agent = "claude", model = "..." }', 2) end
      for field in pairs(value) do
        if not heff_fields[field] then error(("unknown heffatron.heff field %q: use agent or model"):format(tostring(field)), 2) end
      end
      state.heff = {}
      for field in pairs(heff_fields) do set_heff(field, value[field], 2) end
      return
    end
    if key == "terminal_options" then
      if type(value) ~= "table" then error('heffatron.terminal_options must be a table such as { cursor = "bar", line_height = 1.2 }', 2) end
      state.terminal_options = {}
      for field, default in pairs(terminal_option_defaults) do set_terminal_option(field, default, 2) end
      for field, field_value in pairs(value) do set_terminal_option(field, field_value, 2) end
      return
    end
    if key == "font_features" and type(value) == "table" then
      local ok, expected = scalars.font_features(value)
      if not ok then error(("heffatron.font_features must be %s"):format(expected), 2) end
      state.font_features = { table.unpack(value) }
      return
    end
    if key == "fonts" then
      if type(value) ~= "table" then error('heffatron.fonts must be a table such as { ui = "Inter", mono = "Fira Code" }', 2) end
      for field in pairs(value) do
        if not font_fields[field] then error(("unknown heffatron.fonts field %q: use ui, mono or terminal"):format(tostring(field)), 2) end
      end
      state.fonts = {}
      for field in pairs(font_fields) do set_font(field, value[field], 2) end
      return
    end
    local check = scalars[key]
    if not check then error(("heffatron.%s cannot be set"):format(tostring(key)), 2) end
    local ok, expected = check(value)
    if not ok then error(("heffatron.%s must be %s"):format(key, expected), 2) end
    state[key] = value
  end,
})

local modules = {}
function require(name)
  if type(name) ~= "string" or not name:match("^[%w_%-]+[%w_%-%.]*$") then
    error("require takes a module name such as \"themes.dark\"", 2)
  end
  if modules[name] == nil then
    local result = load_file((name:gsub("%.", "/")) .. ".lua")()
    modules[name] = result == nil and true or result
  end
  return modules[name]
end
function dofile(path)
  if type(path) ~= "string" then error("dofile takes a path inside the config folder", 2) end
  return load_file(path)()
end

return state, function(list, owner) return check_list(list, 1, owner) end
"##;

/// Runs init.lua in a fresh, sandboxed Lua state: no io, os, package or
/// bytecode loading, and files only from inside `dir`.
pub fn load(dir: &Path, host: &Host) -> Result<Config, String> {
    load_session(dir, host).map(|(config, _)| config)
}

/// Like [`read`], but also keeps the Lua state, whose palette commands run later.
pub fn read_session(dir: &Path, host: &Host) -> (Loaded, Option<Session>) {
    let result = ensure(dir, "").and_then(|()| load_session(dir, host));
    let (config, session, error) = match result {
        Ok((config, session)) => (Some(config), Some(session), None),
        Err(error) => (None, None, Some(error)),
    };
    (
        Loaded {
            dir: dir.to_string_lossy().into(),
            config,
            error,
        },
        session,
    )
}

/// Runs init.lua and keeps its Lua state alive for the palette commands it added.
pub fn load_session(dir: &Path, host: &Host) -> Result<(Config, Session), String> {
    let root = fs::canonicalize(dir).map_err(|e| format!("Cannot open {}: {e}", dir.display()))?;
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    let steps = Arc::new(AtomicU64::new(0));
    let window = Arc::new(Mutex::new(Window::default()));
    let (config, state, check) = run(&lua, &root, &steps, &window, host).map_err(message)?;
    Ok((
        config,
        Session {
            lua,
            state,
            check,
            steps,
            window,
            items: Mutex::new(Items::default()),
            handlers: Mutex::new(Handlers::default()),
        },
    ))
}

/// Instruction budget, in steps of 10,000, for one run of init.lua or one command.
const STEP_LIMIT: u64 = 5_000;
/// At most this many `heffatron.app` changes per palette command.
const APP_CALLS: usize = 100;

/// What `heffatron.app` sees and records while a palette command runs.
#[derive(Default)]
struct Window {
    /// None outside a command, where changes to the window are refused.
    actions: Option<Recorded>,
    /// What the window shows: `{ state, focused }`, as `heffatron.app.state()` and
    /// `heffatron.app.focused()` return them. A value without `state` is the state itself.
    screen: Option<Value>,
    /// The status bar, a tooltip or a card is being drawn, which must not run Git.
    rendering: bool,
}

/// The palette commands an item ID names, valid until the palette's top level is listed again.
#[derive(Default)]
struct Items {
    next: u64,
    specs: HashMap<u64, RegistryKey>,
}

/// A command from `heffatron.palette.add`, as the palette shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserCommand {
    pub id: u64,
    pub title: String,
    pub description: Option<String>,
    /// Choosing it opens a nested list rather than running it.
    pub has_children: bool,
}

/// A loaded config's Lua state, kept so its palette commands can run until the next reload.
pub struct Session {
    lua: Lua,
    state: Table,
    check: Function,
    steps: Arc<AtomicU64>,
    window: Arc<Mutex<Window>>,
    items: Mutex<Items>,
    handlers: Mutex<Handlers>,
}

impl Session {
    /// The top-level palette commands (`parent` None), or the children of one listed before.
    /// Children given as a function are worked out now, seeing `layout` in
    /// `heffatron.app.state()`.
    pub fn commands(
        &self,
        parent: Option<u64>,
        layout: Option<Value>,
    ) -> Result<Vec<UserCommand>, String> {
        let list: Table = match parent {
            None => {
                self.items.lock().unwrap().specs.clear();
                let asks: Table = self.state.get("asks").map_err(message)?;
                asks.set("fns", self.lua.create_table().map_err(message)?)
                    .map_err(message)?;
                self.state.get("palette").map_err(message)?
            }
            Some(id) => {
                let spec = self.spec(id)?;
                let title: String = spec.get("title").map_err(message)?;
                match spec.get::<LuaValue>("children").map_err(message)? {
                    LuaValue::Table(list) => list,
                    LuaValue::Function(children) => {
                        let list = self.call(layout, false, || children.call::<LuaValue>(()))?;
                        let owner = format!("children of palette command {title:?}");
                        if let Some(problem) = self
                            .check
                            .call::<Option<String>>((list.clone(), owner))
                            .map_err(message)?
                        {
                            return Err(problem);
                        }
                        match list {
                            LuaValue::Table(list) => list,
                            _ => return Err(format!("{title} has no commands")),
                        }
                    }
                    _ => return Err(format!("{title} has no sub-commands")),
                }
            }
        };
        let mut items = self.items.lock().unwrap();
        let mut commands = Vec::new();
        for spec in list.sequence_values::<Table>() {
            let spec = spec.map_err(message)?;
            items.next += 1;
            let id = items.next;
            commands.push(UserCommand {
                id,
                title: spec.get("title").map_err(message)?,
                description: spec.get("description").map_err(message)?,
                has_children: !spec.get::<LuaValue>("children").map_err(message)?.is_nil(),
            });
            let key = self.lua.create_registry_value(spec).map_err(message)?;
            items.specs.insert(id, key);
        }
        Ok(commands)
    }

    /// Runs a listed command's function and returns the window changes it asked for with
    /// `heffatron.app`, in order. An error in the function returns its message, with its
    /// file and line, and no changes.
    pub fn run(&self, id: u64, layout: Option<Value>) -> Result<Recorded, String> {
        let spec = self.spec(id)?;
        let run = match spec.get::<LuaValue>("run").map_err(message)? {
            LuaValue::Function(run) => run,
            _ => return Err("That palette command has sub-commands and nothing to run.".into()),
        };
        self.record(layout, run)
    }

    /// Runs the function a key binding names ([`Binding::function`]), like [`Self::run`].
    pub fn run_binding(&self, function: u64, layout: Option<Value>) -> Result<Recorded, String> {
        let functions: Table = self.state.get("keymap_functions").map_err(message)?;
        match functions.get::<LuaValue>(function).map_err(message)? {
            LuaValue::Function(run) => self.record(layout, run),
            _ => Err("That key binding is gone; the config may have been reloaded.".into()),
        }
    }

    /// Calls the function a `heffatron.ui.input` or `.pick_path` step gave with the
    /// answer, like [`Self::run`]. Each step is answered at most once.
    pub fn answer(
        &self,
        callback: u64,
        answer: &str,
        screen: Option<Value>,
    ) -> Result<Recorded, String> {
        let fns: Table = self
            .state
            .get::<Table>("asks")
            .and_then(|asks| asks.get("fns"))
            .map_err(message)?;
        let LuaValue::Function(run) = fns.get::<LuaValue>(callback).map_err(message)? else {
            return Err("That question is gone; the config may have been reloaded.".into());
        };
        fns.set(callback, mlua::Nil).map_err(message)?;
        let answer = answer.to_string();
        self.record_with(screen, || run.call::<()>(answer))
    }

    /// Runs the scheduled job named `name`, which fell due at `at` (local time, as
    /// "YYYY-MM-DD HH:MM"), like [`Self::run`]. Its function gets `{ name, at }`.
    pub fn run_job(&self, name: &str, at: &str, screen: Option<Value>) -> Result<Recorded, String> {
        let jobs: Table = self.state.get("schedule").map_err(message)?;
        let run = jobs
            .sequence_values::<Table>()
            .filter_map(Result::ok)
            .find(|job| job.get::<String>("name").is_ok_and(|n| n == name))
            .ok_or_else(|| {
                format!("No job is scheduled as {name:?}; the config may have changed.")
            })?
            .get::<Function>("run")
            .map_err(message)?;
        let info = self.lua.create_table().map_err(message)?;
        info.set("name", name).map_err(message)?;
        info.set("at", at).map_err(message)?;
        self.record_with(screen, || run.call::<()>(info))
    }

    fn record(&self, screen: Option<Value>, run: Function) -> Result<Recorded, String> {
        self.record_with(screen, || run.call::<()>(()))
    }

    fn record_with(
        &self,
        screen: Option<Value>,
        body: impl FnOnce() -> mlua::Result<()>,
    ) -> Result<Recorded, String> {
        self.call(screen, true, body)?;
        let mut recorded = self
            .window
            .lock()
            .unwrap()
            .actions
            .take()
            .unwrap_or_default();
        // A list's commands are listed like a palette command's children.
        if let Some(Ask::List { parent, .. }) = &mut recorded.ask {
            let fns: Table = self
                .state
                .get::<Table>("asks")
                .and_then(|asks| asks.get("fns"))
                .map_err(message)?;
            let spec: Table = fns.get(*parent).map_err(message)?;
            fns.set(*parent, mlua::Nil).map_err(message)?;
            let mut items = self.items.lock().unwrap();
            items.next += 1;
            let id = items.next;
            let key = self.lua.create_registry_value(spec).map_err(message)?;
            items.specs.insert(id, key);
            *parent = id;
        }
        Ok(recorded)
    }

    /// Draws the status bar, the chat cards asked for, and the tooltips and sidebar entries
    /// of the workspaces in `tooltips`, from `screen` (`{ state, focused }`). A part that
    /// fails shows its error in its place.
    pub fn render(&self, screen: Value, cards: &[String], tooltips: &[String]) -> Rendered {
        let mut rendered = Rendered::default();
        let mut handlers = self.handlers.lock().unwrap();
        handlers.start_drawing(&self.lua);
        let mut draw = Draw {
            lua: &self.lua,
            handlers: &mut handlers,
            tooltips: 0,
        };
        let result = self.call(Some(screen.clone()), false, || {
            self.window.lock().unwrap().rendering = true;
            let state = json_to_lua(&self.lua, screen_state(&screen))?;
            let statusbar: Table = self.state.get("statusbar")?;
            let titlebar: Table = self.state.get("titlebar")?;
            let header: Table = self.state.get("sidebar_header")?;
            for (bar, name, side, list) in [
                (
                    &statusbar,
                    "statusbar",
                    "left",
                    &mut rendered.statusbar.left,
                ),
                (
                    &statusbar,
                    "statusbar",
                    "right",
                    &mut rendered.statusbar.right,
                ),
                (&titlebar, "titlebar", "left", &mut rendered.titlebar.left),
                (
                    &titlebar,
                    "titlebar",
                    "center",
                    &mut rendered.titlebar.center,
                ),
                (&titlebar, "titlebar", "right", &mut rendered.titlebar.right),
                (
                    &header,
                    "sidebar_header",
                    "left",
                    &mut rendered.sidebar_header.left,
                ),
                (
                    &header,
                    "sidebar_header",
                    "right",
                    &mut rendered.sidebar_header.right,
                ),
            ] {
                let items: Table = bar.get(side)?;
                for item in items.sequence_values::<LuaValue>() {
                    self.steps.store(0, Ordering::Relaxed);
                    let shown = item.and_then(|item| match item {
                        LuaValue::Function(draw) => draw.call::<LuaValue>(state.clone()),
                        other => Ok(other),
                    });
                    match shown
                        .map_err(message)
                        .and_then(|value| segment(&value, 0, &mut draw))
                    {
                        Ok(Some(segment)) => list.push(segment),
                        Ok(None) => {}
                        Err(error) => list.push(failed(&format!("{name}.{side}: {error}"))),
                    }
                }
            }
            let ui: Table = self.state.get("ui")?;
            for (name, ids, find, out) in [
                (
                    "chat_card",
                    cards,
                    lookup_thread as fn(&Value, &str) -> Option<Value>,
                    &mut rendered.chat_cards,
                ),
                (
                    "workspace_tooltip",
                    tooltips,
                    lookup_workspace,
                    &mut rendered.workspace_tooltips,
                ),
                (
                    "workspace_row",
                    tooltips,
                    lookup_workspace,
                    &mut rendered.workspace_rows,
                ),
            ] {
                let function: Option<Function> = ui.get(name)?;
                for id in ids {
                    self.steps.store(0, Ordering::Relaxed);
                    let (Some(function), Some(subject)) = (&function, find(&screen, id)) else {
                        out.insert(id.clone(), Vec::new());
                        continue;
                    };
                    let rows = json_to_lua(&self.lua, &subject)
                        .and_then(|subject| function.call::<LuaValue>(subject))
                        .map_err(message)
                        .and_then(|value| card(&value, &mut draw));
                    out.insert(
                        id.clone(),
                        rows.unwrap_or_else(|error| vec![failed(&format!("ui.{name}: {error}"))]),
                    );
                }
            }
            Ok(())
        });
        if let Err(error) = result {
            rendered.statusbar.left.push(failed(&error));
        }
        rendered
    }

    /// The function an item, menu item or tooltip gave, if its drawing is recent enough.
    fn handler(&self, id: u64, kind: Handler) -> Result<LuaValue, String> {
        let handlers = self.handlers.lock().unwrap();
        match handlers.kept.get(&id) {
            Some((_, found, key)) if *found == kind => {
                self.lua.registry_value(key).map_err(message)
            }
            _ => Err("That item has changed since it was drawn; try again.".into()),
        }
    }

    /// Runs an item's `on_click` function with the click (`{ button, shift, ctrl, alt,
    /// meta }`), or a menu item's function, like [`Self::run`].
    pub fn click(
        &self,
        id: u64,
        event: Option<Value>,
        screen: Option<Value>,
    ) -> Result<Recorded, String> {
        let LuaValue::Function(run) = self.handler(id, Handler::Click)? else {
            unreachable!("only functions are kept for clicks")
        };
        let event = match event {
            Some(event) => json_to_lua(&self.lua, &event).map_err(message)?,
            None => LuaValue::Nil,
        };
        self.record_with(screen, || run.call::<()>(event))
    }

    /// The entries of an item's right-click menu, running its function first if it gave
    /// one. Each item's function is kept for [`Self::click`].
    pub fn menu(&self, id: u64, screen: Option<Value>) -> Result<Vec<MenuItem>, String> {
        let menu = match self.handler(id, Handler::Menu)? {
            LuaValue::Function(build) => self
                .call(screen, false, || build.call::<LuaValue>(()))
                .map_err(|error| format!("menu: {error}"))?,
            list => list,
        };
        let mut handlers = self.handlers.lock().unwrap();
        let mut draw = Draw {
            lua: &self.lua,
            handlers: &mut handlers,
            tooltips: 0,
        };
        draw.menu_items(&menu, 0)
            .map_err(|error| format!("menu: {error}"))
    }

    /// What a tooltip given as a function shows, now that it opens.
    pub fn tooltip(&self, id: u64, screen: Option<Value>) -> Result<Tooltip, String> {
        let LuaValue::Function(build) = self.handler(id, Handler::Tooltip)? else {
            unreachable!("only functions are kept for tooltips")
        };
        let value = self
            .call(screen, false, || build.call::<LuaValue>(()))
            .map_err(|error| format!("tooltip: {error}"))?;
        let mut handlers = self.handlers.lock().unwrap();
        let mut draw = Draw {
            lua: &self.lua,
            handlers: &mut handlers,
            tooltips: 1,
        };
        match value {
            LuaValue::Function(_) => {
                Err("a tooltip function must return text or rows, not another function".into())
            }
            LuaValue::Nil | LuaValue::Boolean(false) => Ok(Tooltip::Rows { rows: Vec::new() }),
            value => draw.tooltip_shown(&value),
        }
    }

    fn spec(&self, id: u64) -> Result<Table, String> {
        let items = self.items.lock().unwrap();
        let key = items
            .specs
            .get(&id)
            .ok_or("That palette command is gone; the config may have been reloaded.")?;
        self.lua.registry_value(key).map_err(message)
    }

    /// Calls Lua with a fresh instruction budget, recording window changes when `record`.
    fn call<T>(
        &self,
        screen: Option<Value>,
        record: bool,
        body: impl FnOnce() -> mlua::Result<T>,
    ) -> Result<T, String> {
        *self.window.lock().unwrap() = Window {
            actions: record.then(Recorded::default),
            screen,
            rendering: false,
        };
        self.steps.store(0, Ordering::Relaxed);
        let result = body().map_err(message);
        let mut window = self.window.lock().unwrap();
        window.screen = None;
        window.rendering = false;
        if result.is_err() {
            window.actions = None;
        }
        result
    }
}

fn run(
    lua: &Lua,
    root: &Path,
    steps: &Arc<AtomicU64>,
    window: &Arc<Mutex<Window>>,
    host: &Host,
) -> mlua::Result<(Config, Table, Function)> {
    lua.set_memory_limit(64 * 1024 * 1024)?;
    // A runaway loop must not hang reloads or the palette.
    let counter = steps.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_, _| {
            if counter.fetch_add(1, Ordering::Relaxed) > STEP_LIMIT {
                return Err(mlua::Error::runtime("config took too long to run"));
            }
            Ok(VmState::Continue)
        },
    )?;
    let globals = lua.globals();
    for name in ["load", "loadfile", "dofile", "require", "collectgarbage"] {
        globals.set(name, mlua::Nil)?;
    }
    let base = root.to_path_buf();
    let load_file = lua.create_function(move |lua, relative: String| {
        let path = fs::canonicalize(base.join(&relative))
            .map_err(|e| mlua::Error::runtime(format!("cannot open {relative}: {e}")))?;
        if !path.starts_with(&base) {
            return Err(mlua::Error::runtime(format!(
                "{relative} is outside the config folder"
            )));
        }
        let source = fs::read_to_string(&path)
            .map_err(|e| mlua::Error::runtime(format!("cannot read {relative}: {e}")))?;
        let name = path
            .strip_prefix(&base)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        lua.load(source)
            .set_name(format!("@{name}"))
            .set_mode(ChunkMode::Text)
            .into_function()
    })?;
    let set = |names: &[&str]| -> mlua::Result<Table> {
        let table = lua.create_table()?;
        for name in names {
            table.set(*name, true)?;
        }
        Ok(table)
    };
    let parse_keys = lua.create_function(|lua, keys: String| {
        Ok(match parse_keys(&keys) {
            Ok(keys) => (LuaValue::Table(lua.create_sequence_from(keys)?), None),
            Err(problem) => (LuaValue::Nil, Some(problem)),
        })
    })?;
    let modes = lua.create_sequence_from(
        MODES
            .iter()
            .map(|(letter, name)| lua.create_sequence_from([*letter, *name]))
            .collect::<mlua::Result<Vec<_>>>()?,
    )?;
    let shared = window.clone();
    let app_call = lua.create_function(move |lua, (name, args): (String, LuaValue)| {
        let mut window = shared.lock().unwrap();
        let outcome = app_call(lua, &mut window, &name, args);
        Ok(match outcome {
            Ok(value) => (true, value),
            Err(error) => (false, LuaValue::String(lua.create_string(error)?)),
        })
    })?;
    let shared = window.clone();
    let git = host.git.clone();
    let git_call = lua.create_function(move |lua, (name, folder): (String, LuaValue)| {
        let query = git_query(&shared.lock().unwrap(), &name, &folder);
        let outcome = query
            .and_then(|query| git(&query))
            .and_then(|value| json_to_lua(lua, &value).map_err(|e| e.to_string()));
        Ok(match outcome {
            Ok(value) => (true, value),
            Err(error) => (false, LuaValue::String(lua.create_string(error)?)),
        })
    })?;
    let mut names: Vec<&str> = APP_FUNCTIONS.to_vec();
    names.extend(["state", "command", "copy"]);
    names.extend(LOOKUPS);
    let (state, check): (Table, Function) = lua
        .load(PRELUDE)
        .set_name("=heffatron")
        .into_function()?
        .call((
            load_file.clone(),
            set(COLORS)?,
            set(TERMINAL)?,
            set(ACTIONS)?,
            parse_keys,
            root.to_string_lossy().to_string(),
            set(&host.agents.iter().map(String::as_str).collect::<Vec<_>>())?,
            app_call,
            set(&names)?,
            modes,
            git_call,
            device_table(lua, &host.device)?,
        ))?;
    lua.load(DEFAULT_KEYMAP)
        .set_name("=default keymap")
        .into_function()?
        .call::<()>(MODIFIER)?;
    lua.load(DEFAULT_UI)
        .set_name("=ui defaults")
        .into_function()?
        .call::<()>(())?;
    load_file.call::<Function>("init.lua")?.call::<()>(())?;
    // Settings for one device, kept in the repository, then for this machine only.
    let mut later = Vec::new();
    if file_name(&host.device.name) {
        later.push(format!("devices/{}.lua", host.device.name));
    }
    later.push("local.lua".into());
    for file in later {
        if root.join(&file).is_file() {
            load_file.call::<Function>(file)?.call::<()>(())?;
        }
    }
    let map = |name: &str| -> mlua::Result<BTreeMap<String, String>> {
        state
            .get::<Table>(name)?
            .pairs::<String, String>()
            .collect()
    };
    let mut keymap = Vec::new();
    let modes: Table = state.get("keymap")?;
    for (letter, _) in MODES {
        let bindings: BTreeMap<String, Table> = modes
            .get::<Table>(*letter)?
            .pairs::<String, Table>()
            .collect::<mlua::Result<_>>()?;
        for binding in bindings.into_values() {
            keymap.push(Binding {
                mode: letter.to_string(),
                keys: binding.get("keys")?,
                action: binding.get("action")?,
                function: binding.get("function")?,
                desc: binding.get("desc")?,
            });
        }
    }
    let config = Config {
        scheme: state.get("scheme")?,
        agent: state.get("agent")?,
        model: state.get("model")?,
        executables: map("executables")?,
        sidebar: state.get("sidebar")?,
        font_scale: state.get("font_scale")?,
        colors: map("colors")?,
        terminal: map("terminal")?,
        keymap,
        panes_mode: state.get("panes_mode")?,
        chord_timeout: state.get("chord_timeout")?,
        heff: {
            let heff: Table = state.get("heff")?;
            HeffConfig {
                agent: heff.get("agent")?,
                model: heff.get("model")?,
            }
        },
        fonts: {
            let fonts: Table = state.get("fonts")?;
            Fonts {
                ui: fonts.get("ui")?,
                mono: fonts.get("mono")?,
                terminal: fonts.get("terminal")?,
            }
        },
        notifications: state.get("notifications")?,
        auto_approve: state.get("auto_approve")?,
        diff: state.get("diff")?,
        chat_full_width: state.get("chat_full_width")?,
        corner_scale: state.get("corner_scale")?,
        island_gap: state.get("island_gap")?,
        shadows: state.get("shadows")?,
        chat_width: state.get("chat_width")?,
        chat_line_height: state.get("chat_line_height")?,
        chat_paragraph_spacing: state.get("chat_paragraph_spacing")?,
        tab_bar_height: state.get("tab_bar_height")?,
        tab_style: state.get("tab_style")?,
        tab_icons: state.get("tab_icons")?,
        island_border: state.get("island_border")?,
        focus_glow: state.get("focus_glow")?,
        motion_scale: state.get("motion_scale")?,
        density: state.get("density")?,
        status_bar: state.get("status_bar")?,
        tool_stripe: state.get("tool_stripe")?,
        vibrancy: state.get("vibrancy")?,
        font_features: state.get("font_features")?,
        titlebar: state.get::<Table>("titlebar")?.get("layout")?,
        titlebar_sidebar_button: state.get::<Table>("titlebar")?.get("sidebar_button")?,
        terminal_options: {
            let options: Table = state.get("terminal_options")?;
            TerminalOptions {
                cursor: options.get("cursor")?,
                cursor_blink: options.get("cursor_blink")?,
                line_height: options.get("line_height")?,
                padding: options.get("padding")?,
                font_weight: options.get("font_weight")?,
                font_size: options.get("font_size")?,
            }
        },
        system_notifications: state.get("system_notifications")?,
        palette_removed: {
            let mut ids = state
                .get::<Table>("palette_removed")?
                .pairs::<String, bool>()
                .map(|pair| pair.map(|(id, _)| id))
                .collect::<mlua::Result<Vec<_>>>()?;
            ids.sort();
            ids
        },
        jobs: state
            .get::<Table>("schedule")?
            .sequence_values::<Table>()
            .map(|job| {
                let job = job?;
                let days: Vec<bool> = job.get("days")?;
                Ok(Job {
                    name: job.get("name")?,
                    times: job.get("times")?,
                    every: job.get("every")?,
                    days: days.try_into().unwrap_or([true; 7]),
                    summary: job.get("summary")?,
                    catch_up: job.get("catch_up")?,
                    on: job.get("on")?,
                })
            })
            .collect::<mlua::Result<_>>()?,
    };
    Ok((config, state, check))
}

/// The app actions Lua can ask for as `heffatron.app.<name>{...}`.
pub const APP_FUNCTIONS: &[&str] = &[
    "new_workspace",
    "select_workspace",
    "rename_workspace",
    "close_workspace",
    "open_tab",
    "split",
    "move_tab",
    "swap_panes",
    "focus",
    "resize",
    "close_tab",
    "type",
];

fn app_call(
    lua: &Lua,
    window: &mut Window,
    name: &str,
    args: LuaValue,
) -> Result<LuaValue, String> {
    let outside = "only works while a palette command runs";
    if name == "state" || name == "focused" || LOOKUPS.contains(&name) {
        let screen = window.screen.as_ref().ok_or(outside)?;
        let found = match name {
            "state" => Some(screen_state(screen).clone()),
            "focused" => Some(
                screen
                    .get("focused")
                    .filter(|_| screen.get("state").is_some())
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Default::default())),
            ),
            _ => {
                let id = match &args {
                    LuaValue::String(id) => id.to_str().map_err(|e| e.to_string())?.to_string(),
                    LuaValue::Nil => return Ok(LuaValue::Nil),
                    _ => return Err("takes an ID from heffatron.app.state()".into()),
                };
                match name {
                    "workspace" => lookup_workspace(screen, &id),
                    "pane" => lookup_pane(screen, &id),
                    "tab" => lookup_tab(screen, &id),
                    _ => lookup_thread(screen, &id),
                }
            }
        };
        return match found {
            Some(value) => json_to_lua(lua, &value).map_err(|e| e.to_string()),
            None => Ok(LuaValue::Nil),
        };
    }
    let recorded = window.actions.as_mut().ok_or(outside)?;
    if name == "ask" {
        if recorded.ask.is_some() {
            return Err("a command asks one question at a time; ask the next from the function that gets the answer".into());
        }
        let LuaValue::Table(request) = &args else {
            return Err("takes a table".into());
        };
        let text = |key: &str| {
            request
                .get::<Option<String>>(key)
                .map_err(|e| e.to_string())
        };
        let prompt = text("prompt")?.unwrap_or_default();
        let placeholder = text("placeholder")?;
        let callback: u64 = request.get("callback").map_err(|e| e.to_string())?;
        recorded.ask = Some(match text("kind")?.as_deref() {
            Some("input") => Ask::Input {
                prompt,
                placeholder,
                default: text("default")?,
                callback,
            },
            Some("pick_path") => Ask::PickPath {
                prompt,
                placeholder,
                default: text("default")?,
                base: text("base")?,
                mode: text("mode")?.unwrap_or_else(|| "dir".into()),
                callback,
            },
            _ => Ask::List {
                prompt,
                placeholder,
                parent: callback,
            },
        });
        return Ok(LuaValue::Nil);
    }
    if recorded.actions.len() + recorded.commands.len() >= APP_CALLS {
        return Err(format!("a command can make at most {APP_CALLS} changes"));
    }
    if name == "copy" {
        let text = match &args {
            LuaValue::String(_) | LuaValue::Integer(_) | LuaValue::Number(_) => {
                text_of("copy", &args)?
            }
            _ => return Err("takes the text to copy".into()),
        };
        recorded.copy = Some(text);
        return Ok(LuaValue::Nil);
    }
    if name == "command" {
        // A built-in palette command, by the ID the "Keyboard shortcuts" list and
        // CONFIG.md give; the window checks that it exists when it runs it.
        let id = match &args {
            LuaValue::String(id) => id.to_str().map_err(|e| e.to_string())?.to_string(),
            _ => return Err("takes a palette command ID, such as \"tab.file\"".into()),
        };
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
        {
            return Err(format!(
                "{id:?} is not a palette command ID, such as \"tab.file\""
            ));
        }
        let after = recorded.actions.len();
        recorded.commands.push(PaletteStep { after, id });
        return Ok(LuaValue::Nil);
    }
    let actions = &mut recorded.actions;
    let mut fields = match args {
        LuaValue::Nil => serde_json::Map::new(),
        LuaValue::Table(_) => match lua_to_json(&args, 0)? {
            Value::Object(fields) => fields,
            Value::Array(items) if items.is_empty() => serde_json::Map::new(),
            _ => return Err("takes a table of named fields, such as { edge = \"right\" }".into()),
        },
        _ => return Err("takes a table of named fields, such as { edge = \"right\" }".into()),
    };
    fields.insert("action".into(), Value::String(name.into()));
    let action: AppAction = serde_json::from_value(Value::Object(fields))
        .map_err(|e| e.to_string().replace('`', "\""))?;
    actions.push(action);
    Ok(LuaValue::Nil)
}

/// `heffatron.app` lookups by ID, beside `state` and `focused`.
const LOOKUPS: [&str; 5] = ["focused", "workspace", "pane", "tab", "thread"];

/// The window's state in a screen value; a value without `state` is the state itself.
fn screen_state(screen: &Value) -> &Value {
    screen.get("state").unwrap_or(screen)
}

fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn has_id(value: &Value, id: &str) -> bool {
    value.get("id").and_then(Value::as_str) == Some(id)
}

/// `value` with more fields, such as the IDs of what holds it.
fn with(value: &Value, fields: &[(&str, Value)]) -> Value {
    let mut value = value.clone();
    if let Value::Object(object) = &mut value {
        for (key, field) in fields {
            object.insert((*key).into(), field.clone());
        }
    }
    value
}

fn lookup_workspace(screen: &Value, id: &str) -> Option<Value> {
    items(screen_state(screen), "workspaces")
        .find(|item| has_id(item, id))
        .cloned()
}

fn lookup_pane(screen: &Value, id: &str) -> Option<Value> {
    items(screen_state(screen), "workspaces").find_map(|space| {
        items(space, "panes")
            .find(|pane| has_id(pane, id))
            .map(|pane| with(pane, &[("workspace", space["id"].clone())]))
    })
}

fn lookup_tab(screen: &Value, id: &str) -> Option<Value> {
    items(screen_state(screen), "workspaces").find_map(|space| {
        items(space, "panes").find_map(|pane| {
            items(pane, "tabs").find(|tab| has_id(tab, id)).map(|tab| {
                with(
                    tab,
                    &[
                        ("pane", pane["id"].clone()),
                        ("workspace", space["id"].clone()),
                    ],
                )
            })
        })
    })
}

/// A thread, with the chat tabs that show it and the workspaces they are in.
fn lookup_thread(screen: &Value, id: &str) -> Option<Value> {
    let state = screen_state(screen);
    let thread = items(state, "threads").find(|item| has_id(item, id))?;
    let (mut tabs, mut workspaces) = (Vec::new(), Vec::new());
    for space in items(state, "workspaces") {
        for pane in items(space, "panes") {
            for tab in items(pane, "tabs") {
                if tab.get("thread").and_then(Value::as_str) == Some(id) {
                    tabs.push(tab["id"].clone());
                    if !workspaces.contains(&space["id"]) {
                        workspaces.push(space["id"].clone());
                    }
                }
            }
        }
    }
    Some(with(
        thread,
        &[
            ("tabs", Value::Array(tabs)),
            ("workspaces", Value::Array(workspaces)),
        ],
    ))
}

/// `heffatron.git.branches(folder)` and `.worktrees(folder)`: read-only, for palette
/// commands and key bindings. A relative folder is in the workspace on screen.
fn git_query(window: &Window, name: &str, folder: &LuaValue) -> Result<GitQuery, String> {
    if window.rendering {
        return Err("only works in palette commands and key bindings, not while drawing the status bar, a tooltip or a card".into());
    }
    let screen = window
        .screen
        .as_ref()
        .ok_or("only works while a palette command runs")?;
    let LuaValue::String(folder) = folder else {
        return Err("takes a folder, such as \"~/code/app\"".into());
    };
    let folder = folder.to_str().map_err(|e| e.to_string())?.to_string();
    let base = screen
        .get("focused")
        .and_then(|focused| focused.get("workspace"))
        .and_then(Value::as_str)
        .and_then(|id| lookup_workspace(screen, id))
        .and_then(|space| {
            space
                .get("folder")
                .and_then(Value::as_str)
                .map(String::from)
        });
    Ok(GitQuery {
        name: name.into(),
        folder,
        base,
    })
}

fn device_table(lua: &Lua, device: &DeviceInfo) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("name", device.name.as_str())?;
    table.set("role", device.role.name())?;
    table.set("os", device.os.as_str())?;
    let capabilities = lua.create_table()?;
    for capability in &device.capabilities {
        capabilities.set(capability.as_str(), true)?;
    }
    table.set("capabilities", capabilities)?;
    Ok(table)
}

/// What the status bar and the cards show, drawn by init.lua's functions.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rendered {
    pub statusbar: Statusbar,
    /// The title band along the top of the window on macOS, when its layout is "band".
    pub titlebar: Titlebar,
    /// The bar above the sidebar's list of workspaces.
    pub sidebar_header: Statusbar,
    /// Rows by thread ID; none hides the card.
    pub chat_cards: BTreeMap<String, Vec<Segment>>,
    /// Rows by workspace ID.
    pub workspace_tooltips: BTreeMap<String, Vec<Segment>>,
    /// Each workspace's entry in the sidebar, by workspace ID.
    pub workspace_rows: BTreeMap<String, Vec<Segment>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Titlebar {
    /// After the window buttons.
    pub left: Vec<Segment>,
    /// Centred in the window.
    pub center: Vec<Segment>,
    /// From the right edge: the first is right-most.
    pub right: Vec<Segment>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Statusbar {
    /// From the left edge.
    pub left: Vec<Segment>,
    /// From the right edge: the first is right-most.
    pub right: Vec<Segment>,
}

/// One status bar segment, or one row of a card: parts side by side.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Segment {
    pub parts: Vec<Part>,
    /// A card row's look: "heading" or "code".
    pub style: Option<String>,
    /// A card row lines up with the text after the icons above it.
    pub indent: bool,
    /// A card row has a line above it.
    pub separator: bool,
    pub tooltip: Option<Tooltip>,
    pub link: Option<String>,
    pub thread: Option<String>,
    /// The `on_click` function to run with [`Session::click`].
    pub click: Option<u64>,
    /// The `menu` to list with [`Session::menu`] on a right click.
    pub menu: Option<u64>,
    /// The Lua error drawing it raised, shown in its place.
    pub error: Option<String>,
}

/// What shows while the pointer rests on a part or row: plain text, rows drawn like a
/// card's, or a function's rows, asked for with [`Session::tooltip`] when it opens.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Tooltip {
    Text { text: String },
    Rows { rows: Vec<Segment> },
    Lazy { id: u64 },
}

/// One entry of a native right-click menu. Choosing an item runs its function with
/// [`Session::click`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MenuItem {
    Separator,
    Item {
        text: String,
        enabled: bool,
        checked: Option<bool>,
        run: Option<u64>,
    },
    Submenu {
        text: String,
        enabled: bool,
        items: Vec<MenuItem>,
    },
}

/// Text or an icon, with its colours and look. A part with `parts` runs them together.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Part {
    pub text: Option<String>,
    pub icon: Option<String>,
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub style: Option<String>,
    pub bold: bool,
    pub small: bool,
    pub grow: bool,
    pub tooltip: Option<Tooltip>,
    pub link: Option<String>,
    pub thread: Option<String>,
    pub click: Option<u64>,
    pub menu: Option<u64>,
    pub parts: Vec<Part>,
}

/// Icons a segment can name instead of giving a Nerd Font glyph.
pub const ICONS: &[&str] = &[
    "chevron-right",
    "folder",
    "folder-plus",
    "plus",
    "minus",
    "panel-left",
    "git-branch",
    "git-commit",
    "git-pull-request",
    "spinner",
    "question",
    "shield-alert",
    "circle-alert",
    "info",
    "terminal",
    "message",
    "globe",
    "bot",
    "check",
    "x",
    "clock",
    "dot",
];
const PART_STYLES: &[&str] = &["pill", "badge", "mode", "keys", "code", "button"];
const ROW_STYLES: &[&str] = &["heading", "code"];
/// At most this many parts in a segment, and rows in a card.
const MAX_PARTS: usize = 64;
const MAX_ROWS: usize = 500;

fn failed(error: &str) -> Segment {
    Segment {
        error: Some(error.to_string()),
        ..Segment::default()
    }
}

/// The named fields and the list items of a table, refusing other keys.
/// A table's named fields and its list items.
type Fields = (Vec<(String, LuaValue)>, Vec<LuaValue>);

fn fields(table: &Table, most: usize) -> Result<Fields, String> {
    let length = table.raw_len();
    let mut named = Vec::new();
    for pair in table.pairs::<LuaValue, LuaValue>() {
        let (key, value) = pair.map_err(message)?;
        match key {
            LuaValue::String(key) => {
                named.push((key.to_str().map_err(|e| e.to_string())?.to_string(), value))
            }
            LuaValue::Integer(index) if index >= 1 && index as usize <= length => {}
            _ => return Err("tables must have names or be lists".into()),
        }
    }
    if length > most {
        return Err(format!("at most {most} items in a list"));
    }
    let list = (1..=length)
        .map(|index| table.raw_get::<LuaValue>(index).map_err(message))
        .collect::<Result<_, _>>()?;
    Ok((named, list))
}

fn text_of(key: &str, value: &LuaValue) -> Result<String, String> {
    match value {
        LuaValue::String(text) => Ok(text.to_str().map_err(|e| e.to_string())?.to_string()),
        LuaValue::Integer(number) => Ok(number.to_string()),
        LuaValue::Number(number) => Ok(number.to_string()),
        other => Err(format!("{key} must be a string, not {}", other.type_name())),
    }
}

fn flag(key: &str, value: &LuaValue) -> Result<bool, String> {
    match value {
        LuaValue::Boolean(on) => Ok(*on),
        other => Err(format!(
            "{key} must be true or false, not {}",
            other.type_name()
        )),
    }
}

fn color(key: &str, value: &LuaValue) -> Result<String, String> {
    let name = text_of(key, value)?;
    let hex = name.strip_prefix('#').is_some_and(|hex| {
        matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
    });
    if hex || COLORS.contains(&name.as_str()) {
        Ok(name.to_lowercase())
    } else {
        Err(format!(
            "{key} must be a theme colour such as \"accent\" or \"green\", or \"#rrggbb\", not {name:?}"
        ))
    }
}

fn one_of(key: &str, value: &LuaValue, allowed: &[&str]) -> Result<String, String> {
    let name = text_of(key, value)?;
    if allowed.contains(&name.as_str()) {
        Ok(name)
    } else {
        Err(format!(
            "{key} must be one of {}, not {name:?}",
            allowed.join(", ")
        ))
    }
}

fn link(value: &LuaValue) -> Result<String, String> {
    let url = text_of("link", value)?;
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(url)
    } else {
        Err(format!(
            "link must be an http or https address, not {url:?}"
        ))
    }
}

/// What the Lua functions an item gives are for: `on_click` and menu items run when
/// chosen, a `menu` is listed on a right click, and a tooltip function runs when its
/// tooltip opens.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Handler {
    Click,
    Menu,
    Tooltip,
}

/// How many drawings' functions stay callable: a click can arrive just after the bar
/// was drawn again, and an open tooltip's rows outlive the drawing that opened it.
const KEPT_DRAWINGS: u64 = 4;

/// Functions the status bar, cards, tooltips and menus gave, by the ID the window
/// holds. Each drawing starts a generation; older ones are dropped.
#[derive(Default)]
struct Handlers {
    next: u64,
    generation: u64,
    kept: HashMap<u64, (u64, Handler, RegistryKey)>,
}

impl Handlers {
    fn start_drawing(&mut self, lua: &Lua) {
        self.generation += 1;
        let oldest = self.generation.saturating_sub(KEPT_DRAWINGS - 1);
        self.kept
            .retain(|_, (generation, _, _)| *generation >= oldest);
        lua.expire_registry_values();
    }
}

/// What turning Lua values into parts, rows and menus needs: somewhere to keep the
/// functions they give.
struct Draw<'a> {
    lua: &'a Lua,
    handlers: &'a mut Handlers,
    /// How many tooltips deep the value being read is.
    tooltips: usize,
}

/// Tooltips can hold rows with tooltips of their own, this many deep.
const MAX_TOOLTIP_DEPTH: usize = 4;
/// At most this many entries in one menu, and submenus this deep.
const MAX_MENU_ITEMS: usize = 200;
const MAX_MENU_DEPTH: usize = 8;

impl Draw<'_> {
    fn keep(&mut self, kind: Handler, value: LuaValue) -> Result<u64, String> {
        let key = self.lua.create_registry_value(value).map_err(message)?;
        self.handlers.next += 1;
        let id = self.handlers.next;
        self.handlers
            .kept
            .insert(id, (self.handlers.generation, kind, key));
        Ok(id)
    }

    fn on_click(&mut self, value: LuaValue) -> Result<u64, String> {
        match value {
            LuaValue::Function(_) => self.keep(Handler::Click, value),
            other => Err(format!(
                "on_click must be a function, not a {}",
                other.type_name()
            )),
        }
    }

    /// A menu is checked when it opens, since a function giving one runs only then.
    fn menu(&mut self, value: LuaValue) -> Result<u64, String> {
        match value {
            LuaValue::Table(_) | LuaValue::Function(_) => self.keep(Handler::Menu, value),
            other => Err(format!(
                "menu must be a list of items, such as heffatron.ui.menu():item(\"Copy\", function() … end), or a function returning one, not a {}",
                other.type_name()
            )),
        }
    }

    fn tooltip(&mut self, value: LuaValue) -> Result<Tooltip, String> {
        match value {
            LuaValue::Function(_) => Ok(Tooltip::Lazy {
                id: self.keep(Handler::Tooltip, value)?,
            }),
            value => self.tooltip_shown(&value),
        }
    }

    /// A tooltip as it shows: text, or rows like a card's.
    fn tooltip_shown(&mut self, value: &LuaValue) -> Result<Tooltip, String> {
        match value {
            LuaValue::String(_) | LuaValue::Integer(_) | LuaValue::Number(_) => Ok(Tooltip::Text {
                text: text_of("tooltip", value)?,
            }),
            LuaValue::Table(_) => {
                if self.tooltips >= MAX_TOOLTIP_DEPTH {
                    return Err(format!(
                        "tooltips are nested more than {MAX_TOOLTIP_DEPTH} deep"
                    ));
                }
                self.tooltips += 1;
                let rows = card(value, self);
                self.tooltips -= 1;
                Ok(Tooltip::Rows {
                    rows: rows.map_err(|error| format!("tooltip {error}"))?,
                })
            }
            other => Err(format!(
                "tooltip must be text, a list of rows such as heffatron.ui.card(), or a function returning one, not a {}",
                other.type_name()
            )),
        }
    }

    /// A menu's entries: "separator", or `{ title, run?, children?, enabled?, checked? }`
    /// as palette commands are written, with children a list of entries.
    fn menu_items(&mut self, value: &LuaValue, depth: usize) -> Result<Vec<MenuItem>, String> {
        if depth > MAX_MENU_DEPTH {
            return Err("submenus are nested too deeply".into());
        }
        let LuaValue::Table(table) = value else {
            return Err(format!(
                "a menu must be a list of items, not a {}",
                value.type_name()
            ));
        };
        let (named, list) = fields(table, MAX_MENU_ITEMS)?;
        if let Some((key, _)) = named.first() {
            return Err(format!(
                "a menu must be a list of items, such as {{ {{ title = \"Copy\", run = function() … end }} }}, not a table with {key:?}"
            ));
        }
        let mut items = Vec::new();
        for entry in list {
            let table = match entry {
                LuaValue::String(text) if text.to_string_lossy() == "separator" => {
                    items.push(MenuItem::Separator);
                    continue;
                }
                LuaValue::Table(table) => table,
                other => {
                    return Err(format!(
                        "a menu item must be \"separator\" or a table such as {{ title = \"Copy\", run = function() … end }}, not {}",
                        lua_to_json(&other, 0).map(|v| v.to_string()).unwrap_or_else(|_| other.type_name().into())
                    ))
                }
            };
            let (named, _) = fields(&table, 0)
                .map_err(|_| "a menu item is a table of named fields, such as { title = \"Copy\", run = function() … end }".to_string())?;
            let mut text = None;
            let mut enabled = true;
            let mut checked = None;
            let mut run = None;
            let mut children = None;
            for (key, value) in named {
                match key.as_str() {
                    "title" => text = Some(text_of("title", &value)?),
                    "enabled" => enabled = flag("enabled", &value)?,
                    "checked" => checked = Some(flag("checked", &value)?),
                    "run" => run = Some(value),
                    "children" => children = Some(value),
                    other => {
                        return Err(format!(
                            "unknown menu item field {other:?}; use title, run, children, enabled or checked"
                        ))
                    }
                }
            }
            let text = text
                .filter(|text| !text.trim().is_empty())
                .ok_or("a menu item needs a title")?;
            items.push(match (run, children) {
                (Some(_), Some(_)) => {
                    return Err(format!(
                        "menu item {text:?} has both run and children; give it one"
                    ))
                }
                (None, Some(children)) => MenuItem::Submenu {
                    items: self
                        .menu_items(&children, depth + 1)
                        .map_err(|error| format!("{text}: {error}"))?,
                    text,
                    enabled,
                },
                (run, None) => MenuItem::Item {
                    run: match run {
                        Some(LuaValue::Function(run)) => {
                            Some(self.keep(Handler::Click, LuaValue::Function(run))?)
                        }
                        Some(other) => {
                            return Err(format!(
                                "menu item {text:?}: run must be a function, not a {}",
                                other.type_name()
                            ))
                        }
                        None => None,
                    },
                    text,
                    enabled,
                    checked,
                },
            });
        }
        Ok(items)
    }
}

/// A part from a string, a table of fields, or a list of parts run together.
fn part(value: &LuaValue, depth: usize, draw: &mut Draw) -> Result<Option<Part>, String> {
    if depth > 8 {
        return Err("parts are nested too deeply".into());
    }
    let table = match value {
        LuaValue::Nil | LuaValue::Boolean(false) => return Ok(None),
        LuaValue::String(_) | LuaValue::Integer(_) | LuaValue::Number(_) => {
            return Ok(Some(Part {
                text: Some(text_of("text", value)?),
                ..Part::default()
            }))
        }
        LuaValue::Table(table) => table,
        other => {
            return Err(format!(
                "a part must be a string or a table such as {{ text = \"…\", fg = \"accent\" }}, not a {}",
                other.type_name()
            ))
        }
    };
    let (named, list) = fields(table, MAX_PARTS)?;
    let mut part = Part::default();
    for item in &list {
        part.parts.extend(self::part(item, depth + 1, draw)?);
    }
    for (key, value) in named {
        match key.as_str() {
            "text" => part.text = Some(text_of("text", &value)?),
            "icon" => {
                let icon = text_of("icon", &value)?;
                if !ICONS.contains(&icon.as_str()) && !(1..=2).contains(&icon.chars().count()) {
                    return Err(format!(
                        "icon must be a Nerd Font glyph such as \"\\u{{e0a0}}\" or one of {}, not {icon:?}",
                        ICONS.join(", ")
                    ));
                }
                part.icon = Some(icon);
            }
            "fg" => part.fg = Some(color("fg", &value)?),
            "bg" => part.bg = Some(color("bg", &value)?),
            "style" => part.style = Some(one_of("style", &value, PART_STYLES)?),
            "bold" => part.bold = flag("bold", &value)?,
            "small" => part.small = flag("small", &value)?,
            "grow" => part.grow = flag("grow", &value)?,
            "tooltip" => part.tooltip = Some(draw.tooltip(value)?),
            "link" => part.link = Some(link(&value)?),
            "thread" => part.thread = Some(text_of("thread", &value)?),
            "on_click" => part.click = Some(draw.on_click(value)?),
            "menu" => part.menu = Some(draw.menu(value)?),
            // The builder keeps a part's own parts here, so it never reads as a row.
            "parts" => {
                let LuaValue::Table(children) = &value else {
                    return Err("parts must be a list of parts".into());
                };
                let (_, children) = fields(children, MAX_PARTS)?;
                for child in &children {
                    part.parts.extend(self::part(child, depth + 1, draw)?);
                }
            }
            "title" => {
                return Err("title is now tooltip, as in { text = \"…\", tooltip = \"…\" }".into())
            }
            other => return Err(format!("unknown segment field {other:?}")),
        }
    }
    let empty = part.parts.is_empty() && part.text.as_deref().unwrap_or("").is_empty();
    Ok((!empty || part.icon.is_some()).then_some(part))
}

/// Fields only a row has: a table with one of these and no text, icon or parts is an
/// empty row.
const ROW_FIELDS: &[&str] = &["indent", "separator"];

/// A status bar segment or card row: a part, or a list of parts with the row's fields.
fn segment(value: &LuaValue, depth: usize, draw: &mut Draw) -> Result<Option<Segment>, String> {
    let LuaValue::Table(table) = value else {
        return Ok(part(value, depth, draw)?.map(|part| Segment {
            parts: vec![part],
            ..Segment::default()
        }));
    };
    if table.raw_len() == 0 {
        // A builder's row with no parts shows nothing, as an empty list of parts does.
        let has = |key: &str| table.raw_get::<LuaValue>(key).map(|value| !value.is_nil());
        let row_field = ROW_FIELDS
            .iter()
            .map(|key| has(key))
            .collect::<mlua::Result<Vec<_>>>();
        let part_field = ["text", "icon", "parts"]
            .iter()
            .map(|key| has(key))
            .collect::<mlua::Result<Vec<_>>>();
        if row_field.map_err(message)?.contains(&true)
            && !part_field.map_err(message)?.contains(&true)
        {
            return Ok(None);
        }
        return Ok(part(value, depth, draw)?.map(|part| Segment {
            parts: vec![part],
            ..Segment::default()
        }));
    }
    let (named, list) = fields(table, MAX_PARTS)?;
    let mut segment = Segment::default();
    for item in &list {
        segment.parts.extend(part(item, depth + 1, draw)?);
    }
    for (key, value) in named {
        match key.as_str() {
            "style" => segment.style = Some(one_of("style", &value, ROW_STYLES)?),
            "indent" => segment.indent = flag("indent", &value)?,
            "separator" => segment.separator = flag("separator", &value)?,
            "tooltip" => segment.tooltip = Some(draw.tooltip(value)?),
            "link" => segment.link = Some(link(&value)?),
            "thread" => segment.thread = Some(text_of("thread", &value)?),
            "on_click" => segment.click = Some(draw.on_click(value)?),
            "menu" => segment.menu = Some(draw.menu(value)?),
            "title" => return Err("title is now tooltip, as in { \"…\", tooltip = \"…\" }".into()),
            other => {
                return Err(format!(
                    "unknown field {other:?} on a list of parts; use style, indent, separator, tooltip, link, thread, on_click or menu"
                ))
            }
        }
    }
    Ok((!segment.parts.is_empty()).then_some(segment))
}

/// A card's rows, from a function's list of rows; nil or an empty list hides the card.
fn card(value: &LuaValue, draw: &mut Draw) -> Result<Vec<Segment>, String> {
    let table = match value {
        LuaValue::Nil | LuaValue::Boolean(false) => return Ok(Vec::new()),
        LuaValue::Table(table) => table,
        other => {
            return Err(format!(
                "must return a list of rows, not a {}",
                other.type_name()
            ))
        }
    };
    let (named, rows) = fields(table, MAX_ROWS)?;
    if let Some((key, _)) = named.first() {
        return Err(format!(
            "must return a list of rows, such as {{ {{ \"text\" }} }}, not a table with {key:?}"
        ));
    }
    let mut list = Vec::new();
    for row in &rows {
        list.extend(segment(row, 0, draw)?);
    }
    Ok(list)
}

/// A Lua value as JSON: a table with keys 1..n is an array, any other an object.
fn lua_to_json(value: &LuaValue, depth: usize) -> Result<Value, String> {
    if depth > 32 {
        return Err("the table is nested too deeply".into());
    }
    Ok(match value {
        LuaValue::Nil => Value::Null,
        LuaValue::Boolean(b) => Value::Bool(*b),
        LuaValue::Integer(i) => Value::from(*i),
        LuaValue::Number(n) => serde_json::Number::from_f64(*n)
            .map(Value::Number)
            .ok_or("numbers must be finite")?,
        LuaValue::String(s) => Value::String(s.to_str().map_err(|e| e.to_string())?.to_string()),
        LuaValue::Table(table) => {
            let length = table.raw_len();
            let pairs: Vec<(LuaValue, LuaValue)> = table
                .pairs::<LuaValue, LuaValue>()
                .collect::<mlua::Result<_>>()
                .map_err(|e| e.to_string())?;
            if length > 0 && pairs.len() == length {
                let mut items = Vec::with_capacity(length);
                for index in 1..=length {
                    let item: LuaValue = table.raw_get(index).map_err(|e| e.to_string())?;
                    items.push(lua_to_json(&item, depth + 1)?);
                }
                Value::Array(items)
            } else {
                let mut fields = serde_json::Map::new();
                for (key, item) in pairs {
                    let LuaValue::String(key) = key else {
                        return Err("table keys must be names or a list".into());
                    };
                    let key = key.to_str().map_err(|e| e.to_string())?.to_string();
                    fields.insert(key, lua_to_json(&item, depth + 1)?);
                }
                Value::Object(fields)
            }
        }
        other => {
            return Err(format!(
                "a {} cannot be sent to the window",
                other.type_name()
            ))
        }
    })
}

fn json_to_lua(lua: &Lua, value: &Value) -> mlua::Result<LuaValue> {
    Ok(match value {
        Value::Null => LuaValue::Nil,
        Value::Bool(b) => LuaValue::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => LuaValue::Integer(i),
            None => LuaValue::Number(n.as_f64().unwrap_or_default()),
        },
        Value::String(s) => LuaValue::String(lua.create_string(s)?),
        Value::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.iter().enumerate() {
                table.raw_set(index + 1, json_to_lua(lua, item)?)?;
            }
            LuaValue::Table(table)
        }
        Value::Object(fields) => {
            let table = lua.create_table_with_capacity(0, fields.len())?;
            for (key, item) in fields {
                table.raw_set(key.as_str(), json_to_lua(lua, item)?)?;
            }
            LuaValue::Table(table)
        }
    })
}

/// Named keys in Vim notation, as `<Name>`, with the aliases each also accepts.
const NAMED_KEYS: &[(&str, &[&str])] = &[
    ("CR", &["cr", "enter", "return"]),
    ("Esc", &["esc", "escape"]),
    ("Tab", &["tab"]),
    ("Space", &["space"]),
    ("BS", &["bs", "backspace"]),
    ("Del", &["del", "delete"]),
    ("Up", &["up"]),
    ("Down", &["down"]),
    ("Left", &["left"]),
    ("Right", &["right"]),
    ("Home", &["home"]),
    ("End", &["end"]),
    ("PageUp", &["pageup"]),
    ("PageDown", &["pagedown"]),
    ("F1", &["f1"]),
    ("F2", &["f2"]),
    ("F3", &["f3"]),
    ("F4", &["f4"]),
    ("F5", &["f5"]),
    ("F6", &["f6"]),
    ("F7", &["f7"]),
    ("F8", &["f8"]),
    ("F9", &["f9"]),
    ("F10", &["f10"]),
    ("F11", &["f11"]),
    ("F12", &["f12"]),
];

/// A key press's name as [`parse_keys`] names keys in bindings, for presses the window's
/// own key listener never sees. `named` is a named key such as `"Esc"` or `"F5"`; otherwise
/// `text` is the character the key types with Shift but no other modifier. Modifiers are
/// Ctrl, Alt, Cmd and Shift. None for a key no binding can name.
pub fn key_name(named: Option<&str>, text: &str, modifiers: [bool; 4]) -> Option<String> {
    let [ctrl, alt, cmd, shift] = modifiers;
    let mut prefix = String::new();
    for (on, letter) in [(ctrl, "C-"), (alt, "A-"), (cmd, "D-"), (shift, "S-")] {
        if on {
            prefix.push_str(letter);
        }
    }
    let mut chars = text.chars();
    let notation = match (named, chars.next(), chars.next()) {
        (Some(name), _, _) => format!("<{prefix}{name}>"),
        (None, Some(c), None) if c.is_control() => return None,
        (None, Some('<'), None) => format!("<{prefix}lt>"),
        (None, Some('>'), None) if ctrl || alt || cmd => format!("<{prefix}gt>"),
        // Shift is already in the character's case.
        (None, Some(c), None) if !(ctrl || alt || cmd) => c.to_string(),
        (None, Some(c), None) => format!("<{prefix}{c}>"),
        _ => return None,
    };
    parse_keys(&notation).ok()?.pop()
}

/// Whether a browser tab's page gives the key `name` up to the keymap: it starts a PROMPT
/// binding, the mode a page that has the keyboard is in, and is a shortcut rather than
/// typing, so it has Ctrl, Alt or Cmd, or is Escape or a function key. The rest of the
/// chord is typed in the window, as focus leaves the page.
pub fn page_shortcut(keymap: &[Binding], name: &str) -> bool {
    let inner = name.strip_prefix('<').and_then(|n| n.strip_suffix('>'));
    let shortcut = inner.is_some_and(|inner| {
        let key = inner.rsplit('-').next().unwrap_or(inner);
        let modifiers = &inner[..inner.len() - key.len()];
        modifiers.contains(['C', 'A', 'D'])
            || key == "Esc"
            || (key.len() > 1 && key.starts_with('F') && key[1..].parse::<u8>().is_ok())
    });
    shortcut
        && keymap
            .iter()
            .any(|binding| binding.mode == "i" && binding.keys.first().is_some_and(|k| k == name))
}

/// Splits keys in Vim notation, such as `"<C-s>h"` or `" ff"`, into one canonical name
/// per key, the form the window matches key presses against:
///
/// - A character is that key; an upper-case letter is Shift and the letter, so `"G"`
///   and `"<S-g>"` are both `"G"`. A space is `"<Space>"` and `<` is `"<lt>"`.
/// - `<…>` is a named key, such as `<CR>` or `<Esc>`, or a key with modifiers: `C-`
///   Ctrl, `A-` or `M-` Alt, `D-` Cmd and `S-` Shift, in any order and either case.
///   Letters after a modifier ignore their case, as in Vim (`<C-S>` is Ctrl+S; Ctrl+Shift+S
///   is `<C-S-s>`), and Shift is dropped from other characters, which already say
///   whether Shift typed them.
/// - Canonical names put the modifiers in the order C, A, D, S: `"<C-A-x>"`.
pub fn parse_keys(text: &str) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let bracket = (first == '<')
            .then(|| rest.find('>'))
            .flatten()
            .filter(|end| *end > 1);
        let key = match bracket {
            Some(end) => {
                let key = bracketed(&rest[1..end])?;
                rest = &rest[end + 1..];
                key
            }
            None => {
                rest = &rest[first.len_utf8()..];
                if first.is_control() {
                    return Err("control characters are not keys; write them as <C-x>".into());
                }
                canonical(&mut [false; 4], first.to_string())
            }
        };
        keys.push(key);
    }
    if keys.is_empty() {
        return Err("no keys".into());
    }
    Ok(keys)
}

/// The key a `<…>` names.
fn bracketed(inner: &str) -> Result<String, String> {
    let mut modifiers = [false; 4];
    let mut rest = inner;
    // A modifier is one letter and a dash, as long as a key follows it.
    while rest.len() > 2 && rest.as_bytes()[1] == b'-' {
        let index = match rest.as_bytes()[0].to_ascii_lowercase() {
            b'c' => 0,
            b'a' | b'm' => 1,
            b'd' => 2,
            b's' => 3,
            _ => {
                return Err(format!(
                    "unknown modifier in <{inner}>: use C-, A-, M-, D- or S-"
                ))
            }
        };
        modifiers[index] = true;
        rest = &rest[2..];
    }
    let lower = rest.to_ascii_lowercase();
    let name = match lower.as_str() {
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "bar" => "|".to_string(),
        "bslash" => "\\".to_string(),
        _ if rest.chars().count() == 1 && modifiers.iter().any(|m| *m) => {
            // Vim ignores a letter's case after a modifier: <C-S> is Ctrl+S.
            rest.to_lowercase()
        }
        _ => match NAMED_KEYS
            .iter()
            .find(|(_, names)| names.contains(&lower.as_str()))
        {
            Some((name, _)) => format!("<{name}>"),
            None => return Err(format!("unknown key <{inner}>")),
        },
    };
    Ok(canonical(&mut modifiers, name))
}

/// The canonical name for a key with `modifiers` (Ctrl, Alt, Cmd, Shift): a character, or
/// a named key in angle brackets such as `"<CR>"`.
fn canonical(modifiers: &mut [bool; 4], key: String) -> String {
    let mut chars = key.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    let mut name = match single {
        Some(c) if c.is_ascii_uppercase() => {
            modifiers[3] = true;
            c.to_ascii_lowercase().to_string()
        }
        Some(c) if c.is_ascii_lowercase() => key,
        Some(' ') => "Space".into(),
        Some('<') => {
            modifiers[3] = false;
            "lt".into()
        }
        Some('>') if modifiers.iter().any(|m| *m) => {
            modifiers[3] = false;
            "gt".into()
        }
        Some(_) => {
            // A symbol or digit already says whether Shift typed it.
            modifiers[3] = false;
            key
        }
        None => key.trim_matches(|c| c == '<' || c == '>').to_string(),
    };
    let letter = single.is_some_and(|c| c.is_ascii_alphabetic());
    let [ctrl, alt, cmd, shift] = *modifiers;
    if letter && shift && !(ctrl || alt || cmd) {
        return name.to_ascii_uppercase();
    }
    if name.chars().count() == 1 && !(ctrl || alt || cmd || shift) {
        return name;
    }
    let mut prefix = String::new();
    for (on, letter) in [(ctrl, "C-"), (alt, "A-"), (cmd, "D-"), (shift, "S-")] {
        if on {
            prefix.push_str(letter);
        }
    }
    name.insert_str(0, &prefix);
    format!("<{name}>")
}

/// The Lua error with its file and line, without Rust wrappers or the traceback.
fn message(error: mlua::Error) -> String {
    match error {
        mlua::Error::CallbackError { cause, .. } => message((*cause).clone()),
        mlua::Error::RuntimeError(text) | mlua::Error::SyntaxError { message: text, .. } => text
            .split("\nstack traceback")
            .next()
            .unwrap_or_default()
            .trim()
            .to_string(),
        other => other.to_string(),
    }
}

/// Changes whenever a file in the config folder is added, removed or saved.
pub fn fingerprint(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if pending.len() + files.len() < 1000 {
                    pending.push(entry.path());
                }
            } else {
                files.push((entry.path(), meta.modified().ok(), meta.len()));
            }
        }
    }
    files.sort();
    files
}

/// The themes in the config folder's themes/ folder, by name, and the one init.lua loads.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Themes {
    pub names: Vec<String>,
    pub active: Option<String>,
}

pub fn themes(dir: &Path) -> Themes {
    let mut names: Vec<String> = fs::read_dir(dir.join("themes"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(".lua")?;
            valid_theme(stem).then(|| stem.to_string())
        })
        .collect();
    names.sort();
    let active = fs::read_to_string(dir.join("init.lua"))
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| theme_require(line).map(|range| line[range].to_string()))
        });
    Themes { names, active }
}

/// A name `require("themes.<name>")` can load: no dots, which would mean a subfolder.
fn valid_theme(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// Where the theme name is in a line such as `require("themes.dark")`, outside comments.
fn theme_require(line: &str) -> Option<std::ops::Range<usize>> {
    let code = &line[..line.find("--").unwrap_or(line.len())];
    let at = code.find("require")?;
    let mut position = at + "require".len();
    let skip_space = |position: &mut usize| {
        *position += code[*position..].len() - code[*position..].trim_start().len();
    };
    skip_space(&mut position);
    if code[position..].starts_with('(') {
        position += 1;
        skip_space(&mut position);
    }
    let quote = code[position..]
        .chars()
        .next()
        .filter(|c| *c == '"' || *c == '\'')?;
    let start = position + 1;
    let end = start + code[start..].find(quote)?;
    let name = code[start..end].strip_prefix("themes.")?;
    let start = end - name.len();
    Some(start..end)
}

/// Makes init.lua load theme `name`: the name in its `require("themes.…")` line changes,
/// and the rest of the file is kept. Without such a line, one is added before the first
/// line of code, so settings after it still override the theme.
pub fn set_theme(dir: &Path, name: &str) -> Result<(), String> {
    if !themes(dir).names.iter().any(|theme| theme == name) {
        return Err(format!("There is no theme {name} in themes/."));
    }
    edit_init(dir, |lines| {
        if let Some((index, range)) = lines
            .iter()
            .enumerate()
            .find_map(|(index, line)| theme_require(line).map(|range| (index, range)))
        {
            lines[index].replace_range(range, name);
            return;
        }
        let at = lines
            .iter()
            .position(|line| !line.trim().is_empty() && !line.trim_start().starts_with("--"))
            .unwrap_or(lines.len());
        lines.insert(at, format!("require(\"themes.{name}\")"));
    })
}

/// A setting the palette changes by editing init.lua.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Scheme(String),
    Sidebar(String),
    /// None removes the setting, restoring the default.
    FontScale(Option<f64>),
}

impl Setting {
    /// From the palette's `{ key, value }`.
    pub fn parse(key: &str, value: Option<&Value>) -> Result<Self, String> {
        let text = value.and_then(Value::as_str);
        match key {
            "scheme" if matches!(text, Some("dark" | "light")) => {
                Ok(Self::Scheme(text.unwrap().into()))
            }
            "sidebar" if matches!(text, Some("left" | "right")) => {
                Ok(Self::Sidebar(text.unwrap().into()))
            }
            "font_scale" => match value {
                None | Some(Value::Null) => Ok(Self::FontScale(None)),
                Some(value) => value
                    .as_f64()
                    .filter(|scale| (0.5..=2.0).contains(scale))
                    .map(|scale| Self::FontScale(Some(scale)))
                    .ok_or_else(|| "font_scale must be a number from 0.5 to 2.".into()),
            },
            _ => Err(format!("{key} cannot be set to {value:?}.")),
        }
    }
    fn key(&self) -> &'static str {
        match self {
            Self::Scheme(_) => "scheme",
            Self::Sidebar(_) => "sidebar",
            Self::FontScale(_) => "font_scale",
        }
    }
    fn literal(&self) -> Option<String> {
        match self {
            Self::Scheme(value) | Self::Sidebar(value) => Some(format!("\"{value}\"")),
            Self::FontScale(scale) => scale.map(|scale| {
                let text = format!("{:.2}", (scale * 100.0).round() / 100.0);
                text.trim_end_matches('0').trim_end_matches('.').to_string()
            }),
        }
    }
}

/// Whether `line` assigns `heffatron.<key>`, and if it is commented out.
fn assigns(line: &str, key: &str) -> Option<bool> {
    let trimmed = line.trim_start();
    let (commented, code) = match trimmed.strip_prefix("--") {
        Some(rest) => (true, rest.strip_prefix(' ').unwrap_or(rest)),
        None => (false, trimmed),
    };
    let rest = code
        .strip_prefix("heffatron.")?
        .strip_prefix(key)?
        .trim_start();
    (rest.starts_with('=') && !rest.starts_with("==")).then_some(commented)
}

/// Changes one setting in init.lua, editing only its line: the last line setting it is
/// replaced (keeping its indent and trailing comment), else a commented-out example of
/// it is, else a line is added at the end. A line before the theme's `require` would be
/// overridden by the theme, so it moves to the end. Removing a setting deletes its lines.
pub fn set(dir: &Path, setting: &Setting) -> Result<(), String> {
    let key = setting.key();
    let literal = setting.literal();
    edit_init(dir, |lines| {
        let active: Vec<usize> = (0..lines.len())
            .filter(|index| assigns(&lines[*index], key) == Some(false))
            .collect();
        let Some(literal) = literal else {
            for index in active.into_iter().rev() {
                lines.remove(index);
            }
            return;
        };
        let theme = lines.iter().rposition(|line| theme_require(line).is_some());
        let written = |line: &str| {
            let indent = &line[..line.len() - line.trim_start().len()];
            let comment = line
                .find('=')
                .and_then(|at| line[at..].find("--").map(|offset| &line[at + offset..]))
                .map(|comment| format!(" {comment}"))
                .unwrap_or_default();
            format!("{indent}heffatron.{key} = {literal}{comment}")
        };
        match active.last() {
            Some(&index) if theme.is_none_or(|theme| index > theme) => {
                lines[index] = written(&lines[index]);
            }
            Some(&index) => {
                lines.remove(index);
                lines.push(format!("heffatron.{key} = {literal}"));
            }
            None => {
                let example = lines
                    .iter()
                    .rposition(|line| assigns(line, key) == Some(true))
                    .filter(|index| theme.is_none_or(|theme| *index > theme));
                match example {
                    Some(index) => lines[index] = format!("heffatron.{key} = {literal}"),
                    None => lines.push(format!("heffatron.{key} = {literal}")),
                }
            }
        }
    })
}

/// Rewrites init.lua line by line, keeping its newlines (LF or CRLF) and final newline.
fn edit_init(dir: &Path, edit: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
    let path = dir.join("init.lua");
    let text = fs::read_to_string(&path).map_err(|e| format!("Cannot read init.lua: {e}"))?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    edit(&mut lines);
    let mut body = lines.join(newline);
    if text.ends_with('\n') || text.is_empty() {
        body.push_str(newline);
    }
    if body != text {
        fs::write(&path, body).map_err(|e| format!("Cannot save init.lua: {e}"))?;
    }
    Ok(())
}
