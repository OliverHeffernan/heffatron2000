//! The user's Lua config: `~/.config/heffatron2000/init.lua` and anything it loads.
//! The app defines the `heffatron` API and runs init.lua; everything else, such as
//! which theme file is active, is up to the Lua code.
use crate::app_actions::AppAction;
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
    "prompt_send",
    "terminal_back",
    "command_palette",
    "heff",
    "new_workspace",
    "new_tab",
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
    /// Accept every approval request agents make, without asking.
    pub auto_approve: bool,
    /// How file edits in the chat show their diff: "inline" or "side-by-side".
    pub diff: String,
    /// Let the chat column fill its pane instead of capping it at a readable width.
    pub chat_full_width: bool,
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

const TEMPLATES: [(&str, &str); 5] = [
    ("init.lua", include_str!("../config-templates/init.lua")),
    ("keymap.lua", KEYMAP),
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

/// The starter keymap: Cmd shortcuts on macOS, Ctrl everywhere else.
#[cfg(target_os = "macos")]
pub const KEYMAP: &str = include_str!("../config-templates/keymaps/mac.lua");
#[cfg(not(target_os = "macos"))]
pub const KEYMAP: &str = include_str!("../config-templates/keymaps/windows.lua");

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
local load_file, colors_keys, terminal_keys, actions, valid_key, dir, agents, app_call, app_names = ...
local state = { scheme = "dark", sidebar = "left", font_scale = 1.1, colors = {}, terminal = {}, keymap = {}, executables = {}, palette = {}, heff = {}, notifications = "bottom-right", auto_approve = false, diff = "inline", chat_full_width = false }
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

return state, function(list, owner) return check_list(list, 1, owner) end
"##;

/// Runs init.lua in a fresh, sandboxed Lua state: no io, os, package or
/// bytecode loading, and files only from inside `dir`.
pub fn load(dir: &Path) -> Result<Config, String> {
    load_session(dir).map(|(config, _)| config)
}

/// Like [`read`], but also keeps the Lua state, whose palette commands run later.
pub fn read_session(dir: &Path) -> (Loaded, Option<Session>) {
    let result = ensure(dir, "").and_then(|()| load_session(dir));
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
pub fn load_session(dir: &Path) -> Result<(Config, Session), String> {
    let root = fs::canonicalize(dir).map_err(|e| format!("Cannot open {}: {e}", dir.display()))?;
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    let steps = Arc::new(AtomicU64::new(0));
    let window = Arc::new(Mutex::new(Window::default()));
    let (config, state, check) = run(&lua, &root, &steps, &window).map_err(message)?;
    Ok((
        config,
        Session {
            lua,
            state,
            check,
            steps,
            window,
            items: Mutex::new(Items::default()),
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
    actions: Option<Vec<AppAction>>,
    /// The window's layout, as `heffatron.app.state()` returns it.
    layout: Option<Value>,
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
    pub fn run(&self, id: u64, layout: Option<Value>) -> Result<Vec<AppAction>, String> {
        let spec = self.spec(id)?;
        let run = match spec.get::<LuaValue>("run").map_err(message)? {
            LuaValue::Function(run) => run,
            _ => return Err("That palette command has sub-commands and nothing to run.".into()),
        };
        self.call(layout, true, || run.call::<()>(()))?;
        Ok(self
            .window
            .lock()
            .unwrap()
            .actions
            .take()
            .unwrap_or_default())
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
        layout: Option<Value>,
        record: bool,
        body: impl FnOnce() -> mlua::Result<T>,
    ) -> Result<T, String> {
        *self.window.lock().unwrap() = Window {
            actions: record.then(Vec::new),
            layout,
        };
        self.steps.store(0, Ordering::Relaxed);
        let result = body().map_err(message);
        let mut window = self.window.lock().unwrap();
        window.layout = None;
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
    let valid_key = lua.create_function(|_, key: String| Ok(valid_key(&key)))?;
    let shared = window.clone();
    let app_call = lua.create_function(move |lua, (name, args): (String, LuaValue)| {
        let mut window = shared.lock().unwrap();
        let outcome = app_call(lua, &mut window, &name, args);
        Ok(match outcome {
            Ok(value) => (true, value),
            Err(error) => (false, LuaValue::String(lua.create_string(error)?)),
        })
    })?;
    let mut names: Vec<&str> = APP_FUNCTIONS.to_vec();
    names.push("state");
    let (state, check): (Table, Function) = lua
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
            app_call,
            set(&names)?,
        ))?;
    load_file.call::<Function>("init.lua")?.call::<()>(())?;
    let map = |name: &str| -> mlua::Result<BTreeMap<String, String>> {
        state
            .get::<Table>(name)?
            .pairs::<String, String>()
            .collect()
    };
    let config = Config {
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
        auto_approve: state.get("auto_approve")?,
        diff: state.get("diff")?,
        chat_full_width: state.get("chat_full_width")?,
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
    if name == "state" {
        let layout = window.layout.as_ref().ok_or(outside)?;
        return json_to_lua(lua, layout).map_err(|e| e.to_string());
    }
    let actions = window.actions.as_mut().ok_or(outside)?;
    if actions.len() >= APP_CALLS {
        return Err(format!("a command can make at most {APP_CALLS} changes"));
    }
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
