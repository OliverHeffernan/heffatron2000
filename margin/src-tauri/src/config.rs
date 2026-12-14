//! The user's Lua config: `~/.config/heffatron2000/init.lua` and anything it loads.
//! The app defines the `heffatron` API and runs init.lua; everything else, such as
//! which theme file is active, is up to the Lua code.
use mlua::{ChunkMode, Function, HookTriggers, Lua, LuaOptions, StdLib, Table, VmState};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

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
    "prompt_send",
    "terminal_back",
    "heff",
];
/// Corners notifications can stack in, such as Heff's approval requests.
pub const CORNERS: &[&str] = &["bottom-right", "bottom-left", "top-right", "top-left"];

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
    pub keymap: BTreeMap<String, String>,
    /// Heff's own agent and model; unset values fall back to `agent` and `model`.
    pub heff: HeffConfig,
    /// The screen corner notifications stack in.
    pub notifications: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct HeffConfig {
    pub agent: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub dir: String,
    pub config: Option<Config>,
    pub error: Option<String>,
}

const TEMPLATES: [(&str, &str); 4] = [
    ("init.lua", include_str!("../config-templates/init.lua")),
    (
        "themes/dark.lua",
        include_str!("../config-templates/themes/dark.lua"),
    ),
    (
        "themes/light.lua",
        include_str!("../config-templates/themes/light.lua"),
    ),
    (
        "themes/icecold.lua",
        include_str!("../config-templates/themes/icecold.lua"),
    ),
];

/// Earlier versions of built-in themes, replaced by the current template only while
/// the user's copy is still exactly what an older version wrote.
const PREVIOUS_THEMES: [(&str, &str); 2] = [
    (
        "themes/dark.lua",
        include_str!("../config-templates/themes/previous/dark.lua"),
    ),
    (
        "themes/light.lua",
        include_str!("../config-templates/themes/previous/light.lua"),
    ),
];

/// Creates the starter config when there is no init.lua, appending `extra` (such as
/// settings carried over from an older version) to it. Files the user changed are never
/// overwritten; unedited built-in themes are updated to their current colours.
pub fn ensure(dir: &Path, extra: &str) -> Result<(), String> {
    if dir.join("init.lua").exists() {
        upgrade_themes(dir);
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
    Ok(())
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
pub fn read(dir: &Path) -> Loaded {
    let result = ensure(dir, "").and_then(|()| load(dir));
    Loaded {
        dir: dir.to_string_lossy().into(),
        error: result.as_ref().err().cloned(),
        config: result.ok(),
    }
}

const PRELUDE: &str = r##"
local load_file, colors_keys, terminal_keys, actions, valid_key, dir, agents = ...
local state = { scheme = "dark", sidebar = "left", font_scale = 1.1, colors = {}, terminal = {}, keymap = {}, executables = {}, heff = {}, notifications = "bottom-right" }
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
}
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
}
-- Names from before workspaces replaced threads.
local renamed = { next_thread = "next_workspace", previous_thread = "previous_workspace" }
function api.keymap.set(action, key)
  action = renamed[action] or action
  if not actions[action] then error(("unknown keymap action %q"):format(tostring(action)), 2) end
  if type(key) ~= "string" or not valid_key(key) then
    error(("invalid key %q for %s"):format(tostring(key), action), 2)
  end
  state.keymap[action] = key:lower()
end

heffatron = setmetatable({}, {
  __index = function(_, key)
    if scalars[key] then return state[key] end
    return api[key]
  end,
  __newindex = function(_, key, value)
    if key == "heff" then
      if type(value) ~= "table" then error('heffatron.heff must be a table such as { agent = "claude", model = "..." }', 2) end
      for field in pairs(value) do
        if not heff_fields[field] then error(("unknown heffatron.heff field %q: use agent or model"):format(tostring(field)), 2) end
      end
      state.heff = {}
      for field in pairs(heff_fields) do set_heff(field, value[field], 2) end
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

return state
"##;

/// Runs init.lua in a fresh, sandboxed Lua state: no io, os, package or
/// bytecode loading, and files only from inside `dir`.
pub fn load(dir: &Path) -> Result<Config, String> {
    let root = fs::canonicalize(dir).map_err(|e| format!("Cannot open {}: {e}", dir.display()))?;
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    run(&lua, &root).map_err(message)
}

fn run(lua: &Lua, root: &Path) -> mlua::Result<Config> {
    lua.set_memory_limit(64 * 1024 * 1024)?;
    // A runaway loop must not hang reloads.
    let steps = AtomicU64::new(0);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_, _| {
            if steps.fetch_add(1, Ordering::Relaxed) > 5_000 {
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
    let valid_key = lua.create_function(|_, key: String| Ok(valid_key(&key)))?;
    let state: Table = lua
        .load(PRELUDE)
        .set_name("=heffatron")
        .into_function()?
        .call((
            load_file.clone(),
            set(COLORS)?,
            set(TERMINAL)?,
            set(ACTIONS)?,
            valid_key,
            root.to_string_lossy().to_string(),
            set(&crate::harness::all()
                .map(|h| h.info().id)
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>())?,
        ))?;
    load_file.call::<Function>("init.lua")?.call::<()>(())?;
    let map = |name: &str| -> mlua::Result<BTreeMap<String, String>> {
        state
            .get::<Table>(name)?
            .pairs::<String, String>()
            .collect()
    };
    Ok(Config {
        scheme: state.get("scheme")?,
        agent: state.get("agent")?,
        model: state.get("model")?,
        executables: map("executables")?,
        sidebar: state.get("sidebar")?,
        font_scale: state.get("font_scale")?,
        colors: map("colors")?,
        terminal: map("terminal")?,
        keymap: map("keymap")?,
        heff: {
            let heff: Table = state.get("heff")?;
            HeffConfig {
                agent: heff.get("agent")?,
                model: heff.get("model")?,
            }
        },
        notifications: state.get("notifications")?,
    })
}

/// A key such as "ctrl+shift+l": modifiers joined with +, then one key.
/// One key, or a sequence of keys separated by spaces such as "g g".
fn valid_key(key: &str) -> bool {
    let key = key.to_lowercase();
    let steps: Vec<&str> = key.split_whitespace().collect();
    !steps.is_empty() && steps.iter().all(|step| valid_step(step))
}

fn valid_step(step: &str) -> bool {
    let mut parts: Vec<&str> = step.split('+').collect();
    let Some(last) = parts.pop() else {
        return false;
    };
    let named = [
        "space", "enter", "escape", "esc", "tab", "up", "down", "left", "right",
    ];
    parts
        .iter()
        .all(|m| ["ctrl", "control", "shift", "alt", "meta", "cmd"].contains(m))
        && (named.contains(&last)
            || (last.chars().count() == 1
                && last
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c.is_ascii_punctuation())))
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
