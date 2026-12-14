# Config

heffatron2000 runs `~/.config/heffatron2000/init.lua` (`%USERPROFILE%\.config\heffatron2000\init.lua` on Windows) on startup and again whenever any file in that folder is saved. The first start creates `init.lua` and three themes in `themes/`: `dark.lua`, `light.lua` and `icecold.lua`. Existing files are never overwritten.

There is no settings panel: this folder is the app's whole configuration. When `init.lua` is first created, agent, model and executable paths saved by older versions are appended to it.

The app only defines the `heffatron` API and runs `init.lua`. Everything else is up to your Lua: a theme is just a file that sets colours, and the active theme is whichever file `init.lua` loads.

```lua
-- init.lua
require("themes.icecold")                       -- runs themes/icecold.lua
heffatron.colors.accent = "#ff9e64"             -- override one colour
heffatron.keymap.set("terminal_back", "ctrl+g")  -- remap an action
```

## API

| | |
|---|---|
| `heffatron.scheme = "dark" \| "light"` | Base theme for any colour left unset. |
| `heffatron.colors.<name> = "#rrggbb"` | `bg panel code hover fg muted faint border accent green red warning focus input-focus syntax-keyword syntax-string syntax-number syntax-function syntax-comment canvas`. Use `heffatron.colors["input-focus"]` for hyphenated names. |
| `heffatron.terminal.<name> = "#rrggbb"` | `background foreground cursor selectionBackground black red green yellow blue magenta cyan white brightBlack brightRed brightGreen brightYellow brightBlue brightMagenta brightCyan brightWhite` |
| `heffatron.keymap.set(action, key)` | Actions below. Keys are modifiers (`ctrl`, `shift`, `alt`, `meta`/`cmd`) joined with `+`, then a letter, digit, symbol (such as `/` or `?`), `space`, `enter`, `escape`, `tab` or an arrow name. Separate keys with spaces for a sequence, such as `"g g"`. |
| `heffatron.agent = "codex" \| "claude"` | Default agent for new threads. Unset uses Codex. |
| `heffatron.model = "name"` | Default model for that agent. Unset uses the CLI's own default. |
| `heffatron.executables.<agent> = "path"` | The CLI to run when it is not on `PATH`. |
| `heffatron.sidebar = "left" \| "right"` | Sidebar side. |
| `heffatron.font_scale = 1.1` | Multiplies every font size, from `0.5` to `2`. Default `1.1`. |
| `heffatron.heff = { agent = "claude", model = "name" }` | Heff's own agent and model (also settable one field at a time, as `heffatron.heff.model = "name"`). Unset fields fall back to `heffatron.agent` and `heffatron.model`; a default model is used only with the default agent. |
| `heffatron.notifications = "bottom-right"` | Corner notifications stack in, such as Heff's approval requests: `"bottom-right"` (default), `"bottom-left"`, `"top-right"` or `"top-left"`. |
| `heffatron.config_dir` | This folder. |
| `require("themes.dark")`, `dofile("x.lua")` | Load other files from this folder. |

Each run starts from the defaults, so deleting a line removes its setting. Unknown names and invalid values are errors shown with their file and line; the last working config stays active until you fix them. The Lua is sandboxed: only `string`, `table`, `math` and `utf8` are available, files load only from this folder, and a run that loops too long is stopped.

Agents can read and edit this folder, so you can ask one to make a theme, switch to it, or remap a key.

## Navigation modes

Modes nest WORKSPACES > PANES > widget (CHAT, TERMINAL) > PROMPT. `enter` moves down a level and `back` (Escape) moves up; the mode follows focus, so clicking into the chat box puts you in PROMPT. Enter on a button, link or field keeps its normal meaning. Escape goes to the terminal (for Neovim and shells), so leaving TERMINAL uses `terminal_back` (default `shift+escape`). The current mode is shown in the status bar. Going back into WORKSPACES while the sidebar is closed pops it out over the panes until you go back down.

| Action | Default | |
|---|---|---|
| `next_workspace`, `previous_workspace` | `j`, `k` | WORKSPACES (the older names `next_thread` and `previous_thread` still work) |
| `pane_left/down/up/right` | `h j k l` | PANES: move focus |
| `move_pane_left/down/up/right` | `shift+h/j/k/l` | PANES: split the tab off in that direction, or move a lone tab into the next group |
| `split_left/down/up/right` | `ctrl+h/j/k/l` | PANES: split the focused pane |
| `previous_tab`, `next_tab` | `y`, `o` | PANES |
| `chat_down`, `chat_up` | `j`, `k` | CHAT: scroll |
| `chat_half_down`, `chat_half_up` | `d`, `u` | CHAT: scroll half a screen |
| `chat_top`, `chat_bottom` | `g g`, `shift+g` | CHAT: jump to the start or end |
| `chat_search`, `chat_search_backward` | `/`, `?` | CHAT: search forward or backward (SEARCH mode). Enter jumps to the match, Escape cancels; capitals make it case-sensitive |
| `chat_next_match`, `chat_previous_match` | `n`, `shift+n` | CHAT: repeat the last search in the same or opposite direction |
| `prompt_send` | `enter` | PROMPT |
| `enter`, `back`, `terminal_back` | `enter`, `escape`, `shift+escape` | All modes |
| `heff` | `cmd+;` | Anywhere in the app, terminals included: open or close Heff |

## Heff

Heff is a meta-agent for heffatron2000 itself. Press `cmd+;` (the `heff` action) anywhere in the app to open its floating prompt, ask it to arrange workspaces, panes and tabs, open terminals, pages or files, start threads on any agent and model, or message threads; press it again or Escape to hide it. Heff is one conversation that survives restarts and never appears as a thread or tab. When a request only needs actions, Heff acts and its window closes by itself.

Heff types into, and can run commands in, only the terminals it opened itself, never yours. Its own tool calls still need your approval, which arrives as a notification in the `heffatron.notifications` corner. Heff's context is cleared only after you confirm, whether you or Heff asked.
