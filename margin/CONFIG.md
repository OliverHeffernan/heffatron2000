# Config

heffatron2000 runs `~/.config/heffatron2000/init.lua` (`%USERPROFILE%\.config\heffatron2000\init.lua` on Windows) on startup and again whenever any file in that folder is saved. The first start creates `init.lua`, `keymap.lua` and three themes in `themes/`: `dark.lua`, `light.lua` and `icecold.lua`. `keymap.lua` sets every keyboard shortcut, with `cmd` on macOS and `ctrl` on Windows and Linux. Existing files are never overwritten, and a config made before `keymap.lua` existed does not get one; its unset shortcuts use the same platform defaults.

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
| `heffatron.agent = "codex" \| "claude" \| "amp"` | Default agent for new threads. Unset uses Codex. |
| `heffatron.model = "name"` | Default model for that agent. Unset uses the CLI's own default. |
| `heffatron.executables.<agent> = "path"` | The CLI to run when it is not on `PATH`. |
| `heffatron.sidebar = "left" \| "right"` | Sidebar side. |
| `heffatron.font_scale = 1.1` | Multiplies every font size, from `0.5` to `2`. Default `1.1`. |
| `heffatron.heff = { agent = "claude", model = "name" }` | Heff's own agent and model (also settable one field at a time, as `heffatron.heff.model = "name"`). Unset fields fall back to `heffatron.agent` and `heffatron.model`; a default model is used only with the default agent. |
| `heffatron.notifications = "bottom-right"` | Corner notifications stack in, such as Heff's approval requests: `"bottom-right"` (default), `"bottom-left"`, `"top-right"` or `"top-left"`. |
| `heffatron.auto_approve = true` | Accepts every approval request from every agent, Heff included, without asking. Default `false`. |
| `heffatron.diff = "inline" \| "side-by-side"` | How an agent's file edits show their changes in the chat. Default `"inline"`. |
| `heffatron.chat_full_width = true` | Lets the chat column, its composer and approval requests fill the pane instead of stopping at 820px. Default `false`. |
| `heffatron.config_dir` | This folder. |
| `heffatron.palette.add(spec)` | Adds a command to the command palette. See below. |
| `heffatron.app.<action>{...}` | Changes the window from a palette command. See below. |
| `require("themes.dark")`, `dofile("x.lua")` | Load other files from this folder. |

Each run starts from the defaults, so deleting a line removes its setting. Unknown names and invalid values are errors shown with their file and line; the last working config stays active until you fix them. The Lua is sandboxed: only `string`, `table`, `math` and `utf8` are available, files load only from this folder, and a run that loops too long is stopped.

Agents can read and edit this folder, so you can ask one to make a theme, switch to it, or remap a key.

## Command palette

`command_palette` (default `cmd+shift+p` on macOS, `ctrl+shift+p` elsewhere, in every mode) opens a searchable list of commands: workspaces, tabs and panes, threads, config, view and folder commands, and any added below. Type to fuzzy-search; recently used commands come first. `list_down` / `list_up` (default `ctrl+j` / `ctrl+k`, or the arrows) move through every list, Enter runs or opens a nested list, Backspace in an empty field goes back up a level, and Escape closes it.

**Open terminal at…** takes a path: `~/…`, an absolute path, or one relative to the focused tab's folder. Matching folders are listed as you type (dotfiles only when the name you type starts with `.`); Tab completes the highlighted one. Enter opens a terminal there in a new tab, `open_split_right` (`cmd+enter`) in a split to the right, `open_split_down` (`cmd+shift+enter`) in a split below, and `open_new_workspace` (`alt+enter`) in a new workspace. **New workspace…** and **Open file…** use the same picker.

Config commands that change a setting (theme, scheme, sidebar side, font size) edit only that line of `init.lua`; switching theme changes the name in its `require("themes.…")` line.

### Your own commands

```lua
heffatron.palette.add({
  title = "Projects",
  children = {
    { title = "heffatron", run = function()
      heffatron.app.split({ edge = "right", open = { terminal = { cwd = "~/code" } } })
    end },
  },
})

-- Children can be a function, run each time that level opens.
heffatron.palette.add({
  title = "Focus pane",
  description = "any pane in the workspace on screen",
  children = function()
    local state, list = heffatron.app.state(), {}
    for _, space in ipairs(state.workspaces) do
      if space.id == state.active then
        for _, pane in ipairs(space.panes) do
          list[#list + 1] = { title = pane.id, run = function() heffatron.app.focus({ pane = pane.id }) end }
        end
      end
    end
    return list
  end,
})
```

A spec is `{ title = "…", description = "…", run = function }` or, instead of `run`, `children` (a list of specs, or a function returning one). Mistakes in a spec are config errors with their file and line. Commands are replaced with the new set each time the config reloads; an error in a command, or in a children function, is shown when you run or open it.

`heffatron.app` mirrors the app actions agents use, with the same fields; it only works while a command runs (or a children function lists):

| | |
|---|---|
| `new_workspace{ folder, name, open, focus, as }` | `open` is `{ terminal = { cwd = "…" } }`, `{ chat = "thread ID" }`, `{ browser = "https://…" }` or `{ file = { path = "…", line = 1 } }` |
| `select_workspace{ workspace }`, `rename_workspace{ workspace, name }`, `close_workspace{ workspace }` | |
| `open_tab{ workspace or pane, open, focus, as }` | |
| `split{ pane or tab, edge = "left"/"right"/"top"/"bottom", open, focus, as }` | |
| `move_tab{ tab, pane, before }`, `swap_panes{ pane, with }`, `focus{ tab or pane }`, `resize{ pane, ratio }`, `close_tab{ tab }` | |
| `type{ tab, text }` | Types into a shell's prompt without pressing Enter. |
| `state()` | The window: `active`, `focusedPane` and `workspaces`, each with `id`, `name`, `folder` and `panes` (`id`, `area`, `tabs`). |

Workspaces, panes and tabs are named by ID (from `state()`), `"active"` for what is on screen, or `"@label"` for something an earlier call in the same command made with `as = "label"`. Folders and files are relative to the workspace on screen; `~/` is your home folder. Changes apply in order after the function returns; one that fails is shown and skipped.

## Navigation modes

Modes nest WORKSPACES > PANES > widget (CHAT, TERMINAL) > PROMPT. `enter` moves down a level and `back` (Escape) moves up; the mode follows focus, so clicking into the chat box puts you in PROMPT. Enter on a button, link or field keeps its normal meaning. Escape goes to the terminal (for Neovim and shells), so leaving TERMINAL uses `terminal_back` (default `shift+escape`). The current mode is shown in the status bar. Going back into WORKSPACES while the sidebar is closed pops it out over the panes until you go back down.

| Action | Default | |
|---|---|---|
| `next_workspace`, `previous_workspace` | `j`, `k` | WORKSPACES (the older names `next_thread` and `previous_thread` still work) |
| `pane_left/down/up/right` | `h j k l` | PANES: move focus |
| `move_pane_left/down/up/right` | `shift+h/j/k/l` | PANES: split the tab off in that direction, or move a lone tab into the next group |
| `split_left/down/up/right` | `ctrl+h/j/k/l` | PANES: split the focused pane |
| `previous_tab`, `next_tab` | `y`, `o` | PANES |
| `rename_tab` | none | Edit the open tab's name in its tab bar; Enter saves, Escape cancels, and an empty name restores the automatic one. A binding with `ctrl`, `cmd` or `alt` works from every mode; a plain key only from PANES. The tab's right-click menu and the command palette also rename tabs |
| `chat_down`, `chat_up` | `j`, `k` | CHAT: scroll |
| `chat_half_down`, `chat_half_up` | `d`, `u` | CHAT: scroll half a screen |
| `chat_top`, `chat_bottom` | `g g`, `shift+g` | CHAT: jump to the start or end |
| `chat_search`, `chat_search_backward` | `/`, `?` | CHAT: search forward or backward (SEARCH mode). Enter jumps to the match, Escape cancels; capitals make it case-sensitive |
| `chat_next_match`, `chat_previous_match` | `n`, `shift+n` | CHAT: repeat the last search in the same or opposite direction |
| `prompt_send` | `enter` | PROMPT |
| `command_palette` | `cmd+shift+p` | All modes: open or close the command palette |
| `enter`, `back`, `terminal_back` | `enter`, `escape`, `shift+escape` | All modes |
| `heff` | `cmd+;` | Anywhere in the app, terminals included: open or close Heff |
| `new_workspace` | `cmd+n` | All modes: new workspace in your home folder |
| `new_tab`, `close_tab` | `cmd+t`, `cmd+w` | All modes, terminals included: open a terminal tab, close the focused tab |
| `list_down`, `list_up` | `ctrl+j`, `ctrl+k` | Command palette and path pickers |
| `open_split_right`, `open_split_down`, `open_new_workspace` | `cmd+enter`, `cmd+shift+enter`, `alt+enter` | Path pickers: where to open the path |
| `copy_message` | `cmd+c` | A chat message's right-click menu |

Defaults shown with `cmd` are `ctrl` on Windows and Linux.

## Heff

Heff is a meta-agent for heffatron2000 itself. Press `cmd+;` (the `heff` action) anywhere in the app to open its floating prompt, ask it to arrange workspaces, panes and tabs, open terminals, pages or files, start threads on any agent and model, or message threads; press it again or Escape to hide it. Heff can start a thread in its own worktree on a branch you name, such as one for a pull request, and put it in a new workspace in that worktree in one step; it can move a chat to another pane or workspace, and close any workspace or tab you ask it to. Heff is one conversation that survives restarts and never appears as a thread or tab. When a request only needs actions, Heff acts and its window closes by itself.

Heff types into, and can run commands in, only the terminals it opened itself, never yours. Its own tool calls still need your approval, which arrives as a notification in the `heffatron.notifications` corner. Heff's context is cleared only after you confirm, whether you or Heff asked.
