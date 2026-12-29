# Config

heffatron2000 runs `~/.config/heffatron2000/init.lua` (`%USERPROFILE%\.config\heffatron2000\init.lua` on Windows) on startup and again whenever any file in that folder is saved. The first start creates `init.lua`, `keymap.lua` and three themes in `themes/`: `dark.lua`, `light.lua` and `icecold.lua`. `keymap.lua` explains how to change key bindings, with examples. Existing files are never overwritten, except an unedited `keymap.lua` from before chords existed, which is replaced by the current one.

There is no settings panel: this folder is the app's whole configuration. When `init.lua` is first created, agent, model and executable paths saved by older versions are appended to it.

The app only defines the `heffatron` API and runs `init.lua`. Everything else is up to your Lua: a theme is just a file that sets colours, and the active theme is whichever file `init.lua` loads.

```lua
-- init.lua
require("themes.icecold")                       -- runs themes/icecold.lua
heffatron.colors.accent = "#ff9e64"             -- override one colour
heffatron.keymap.set("", "<C-s>h", "pane_left")  -- tmux-style chord in every mode
```

## API

| | |
|---|---|
| `heffatron.scheme = "dark" \| "light"` | Base theme for any colour left unset. |
| `heffatron.colors.<name> = "#rrggbb"` | `bg panel code hover fg muted faint border accent green red warning focus input-focus syntax-keyword syntax-string syntax-number syntax-function syntax-comment canvas selection row-hover control-border island-border island-header hint hint_fg hint_border`. Use `heffatron.colors["input-focus"]` for hyphenated names. `canvas` is derived from `bg` when unset, and `selection row-hover control-border island-border island-header` from the other colours; `hint`, `hint_fg` and `hint_border` are the fill, text and border of the link hints `f` draws over browser pages (default yellow with dark text), which also use the `mono` font and `font_scale`. |
| `heffatron.terminal.<name> = "#rrggbb"` | `background foreground cursor selectionBackground black red green yellow blue magenta cyan white brightBlack brightRed brightGreen brightYellow brightBlue brightMagenta brightCyan brightWhite` |
| `heffatron.keymap.set(mode, keys, action, opts)` | Binds a chord of keys in Vim notation. See [Key bindings](#key-bindings). |
| `heffatron.keymap.del(mode, keys)` | Removes a binding, the built-in ones included. |
| `heffatron.chord_timeout = 1000` | Milliseconds to wait for the next key of a chord. Default unset: wait until it comes or Escape. |
| `heffatron.panes_mode = false` | Removes PANES mode. Default `true`. See [Navigation modes](#navigation-modes). |
| `heffatron.agent = "codex" \| "claude" \| "amp" \| "opencode"` | Default agent for new threads. Unset uses Codex. |
| `heffatron.model = "name"` | Default model for that agent. Unset uses the CLI's own default. |
| `heffatron.executables.<agent> = "path"` | The CLI to run when it is not on `PATH`. |
| `heffatron.sidebar = "left" \| "right"` | Sidebar side. |
| `heffatron.font_scale = 1.1` | Multiplies every font size, from `0.5` to `2`. Default `1.1`. Terminals follow it too, unless `heffatron.terminal_options.font_size` is set: their text is the size of chat paragraphs (13px × the scale), and open terminals resize and refit as soon as it changes. |
| `heffatron.fonts = { ui = "SF Pro Text", mono = "Fira Code", terminal = "MesloLGS NF" }` | Fonts by role, each the name of one installed font family (also settable one field at a time, as `heffatron.fonts.mono = "Fira Code"`). `ui` is interface and chat text, `mono` is code, diffs, paths and shortcuts, and `terminal` is terminals and saved terminal output. Unset fields use the bundled fonts: Inter, JetBrains Mono, and for terminals FiraCode Nerd Font when installed, else JetBrains Mono. The bundled fonts stay behind yours as fallbacks, so a missing name or missing characters fall back to them, and terminals keep the bundled Nerd Font symbols for icons. Names cannot contain quotes, commas, semicolons, braces or backslashes. |
| `heffatron.heff = { agent = "claude", model = "name" }` | Heff's own agent and model (also settable one field at a time, as `heffatron.heff.model = "name"`). Unset fields fall back to `heffatron.agent` and `heffatron.model`; a default model is used only with the default agent. |
| `heffatron.notifications = "bottom-right"` | Corner notifications stack in, such as Heff's approval requests: `"bottom-right"` (default), `"bottom-left"`, `"top-right"` or `"top-left"`. |
| `heffatron.system_notifications = false` | Turns off system notifications. By default the app tells your OS when a chat, Heff included, finishes, fails, needs an approval or asks a question while the window is in the background or that chat is not on screen. Default `true`. |
| `heffatron.auto_approve = true` | Accepts every approval request from every agent, Heff included, without asking. Default `false`. |
| `heffatron.diff = "inline" \| "side-by-side"` | How an agent's file edits show their changes in the chat. Default `"inline"`. |
| `heffatron.chat_full_width = true` | Lets the chat column, its composer and approval requests fill the pane instead of stopping at 820px. Default `false`. |
| `heffatron.corner_scale`, `.island_gap`, `.tab_style`, `.motion_scale`, … | The shape, spacing, tabs, motion and terminal look. See [Appearance](#appearance). |
| `heffatron.config_dir` | This folder. |
| `heffatron.device` | Where the config is running: `name` (the computer's name), `role` (`"daemon"` for the background process that runs threads and jobs, `"client"` for a window), `os` (`"macos"`, `"windows"` or `"linux"`) and `capabilities`, a table such as `{ browser = true }`. Read-only. See [Devices](#devices). |
| `heffatron.schedule.add(spec)` | Runs a Lua function at set times. See [Scheduled jobs](#scheduled-jobs). |
| `heffatron.palette.add(spec)` | Adds a command to the command palette. See below. |
| `heffatron.palette.remove("id")` | Hides a built-in command from the command palette, by its ID. See [Removing built-in commands](#removing-built-in-commands). |
| `heffatron.statusbar.left = { … }`, `.right = { … }` | What the status bar shows. See [Status bar, title band, tooltip and chat card](#status-bar-title-band-tooltip-and-chat-card). |
| `heffatron.titlebar.layout`, `.sidebar_button`, `.left`, `.center`, `.right` | Where macOS's window buttons sit, and what the title band shows. See [Appearance](#appearance). |
| `heffatron.sidebar_header.left = { … }`, `.right = { … }` | The buttons in the bar above the sidebar's workspaces. See [Status bar, title band, tooltip and chat card](#status-bar-title-band-tooltip-and-chat-card). |
| `heffatron.ui.workspace_tooltip = function(ws) … end` | The card beside the sidebar when the pointer rests on a workspace. |
| `heffatron.ui.chat_card = function(thread) … end` | The card at the top right of a chat. |
| `heffatron.ui.workspace_row = function(ws) … end` | A workspace's entry in the sidebar. |
| `heffatron.ui.input{…}`, `.pick_path{…}`, `.list{…}` | Palette steps that ask for something. See [Commands with several steps](#commands-with-several-steps). |
| `heffatron.git.branches(dir)`, `.worktrees(dir)` | Read-only Git lookups for palette commands and key bindings. |
| `heffatron.app.<action>{...}` | Changes the window from a palette command or key binding. See below. |
| `require("themes.dark")`, `dofile("x.lua")` | Load other files from this folder. |

Each run starts from the defaults, so deleting a line removes its setting. Unknown names and invalid values are errors shown with their file and line; the last working config stays active until you fix them. The Lua is sandboxed: only `string`, `table`, `math` and `utf8` are available, files load only from this folder, and a run that loops too long is stopped.

Agents can read and edit this folder, so you can ask one to make a theme, switch to it, or remap a key.

## Appearance

Every setting here applies the moment its file is saved, and each has a default that matches the app's built-in look.

| | |
|---|---|
| `heffatron.corner_scale = 1` | Multiplies the radius of every rounded corner: islands, tabs and their trays, buttons, cards, inputs, menus and chat bubbles. `0` squares them all, `2` doubles them. From `0` to `3`. Status dots and other circles stay round. |
| `heffatron.island_gap = 10` | Pixels between two islands, and between an island and the window's edge. From `0` to `40`. The gap between panes stays draggable when it is narrow. |
| `heffatron.island_border = 1` | Width of each island's border in pixels, from `0` (none) to `4`. Its colour is `heffatron.colors["island-border"]`. |
| `heffatron.shadows = false` | Flattens the islands: no shadow under them or under selected tabs and rows, and no highlight along their top edge. Menus, the palette and other popups keep their shadows. Default `true`. |
| `heffatron.focus_glow = false` | The focused island no longer glows in the accent colour; it still lifts a little. Default `true`. |
| `heffatron.density = 1` | Multiplies the padding and gaps inside controls, tabs, cards and messages, from `0.5` (compact) to `2` (roomy). |
| `heffatron.motion_scale = 1` | Multiplies the duration of every animation, from `0` to `3`: `2` is half speed, `0` turns animation off like the system's reduced-motion setting. |
| `heffatron.tab_style = "pill" \| "underline"` | Tabs in a rounded tray (default), or flat with a line under the open one. |
| `heffatron.tab_icons = false` | Tabs show just their name, without the program's icon. Default `true`. |
| `heffatron.tab_bar_height = 40` | Height of each pane's tab bar in pixels, from `32` to `64`. |
| `heffatron.chat_width = 820` | The chat column's widest, in pixels, from `320` to `4000`; in a narrower pane it shrinks with the pane. `heffatron.chat_full_width = true` removes the limit. |
| `heffatron.chat_line_height = 1.5` | Line height of chat text, as a multiple of its size, from `1` to `2.5`. |
| `heffatron.chat_paragraph_spacing = 12` | Pixels between paragraphs, lists, code blocks and tables in chat, from `0` to `48`. |
| `heffatron.font_features = { "ss01", "zero", "-calt" }` | OpenType features for interface text: four-letter tags to turn on, or `-tag` to turn one off. Unset, the bundled Inter gets its alternate digits and letters (`cv11`, `ss01`) and any other `heffatron.fonts.ui` font keeps its own defaults; `{}` turns them all off. |
| `heffatron.status_bar = false` | Hides the status bar. Default `true`. |
| `heffatron.tool_stripe = false` | Hides the strip beside the sidebar holding its button; the sidebar still opens from the keyboard or the palette. Default `true`. |
| `heffatron.titlebar.layout = "align"` | macOS only: where the close, minimise and zoom buttons sit. `"align"` (default) puts the sidebar's header on the canvas beside them, like a pane's tab bar, with its island level with the panes' islands. `"band"` adds a strip across the top for the buttons, filled with `heffatron.titlebar.left`, `.center` and `.right` (see [Status bar, title band, tooltip and chat card](#status-bar-title-band-tooltip-and-chat-card)). `"inside"` puts the buttons in the sidebar's header, as Finder does, and moves the sidebar button from the tool stripe to the left of the top-left pane's first tab; `heffatron.titlebar.sidebar_button = false` removes that button (the sidebar still opens from the keyboard or the palette). Windows and Linux keep their system title bar. |
| `heffatron.vibrancy = true` | macOS only: the window's background turns translucent and blurs the desktop behind it, while the islands stay solid. Default `false`. |
| `heffatron.terminal_options = { cursor = "bar", line_height = 1.2 }` | How terminals draw (also settable one field at a time, as `heffatron.terminal_options.cursor = "bar"`; a whole table resets the fields it leaves out). `cursor`: `"block"` (default), `"bar"` or `"underline"`. `cursor_blink`: default `true`. `line_height`: row height as a multiple of the font's, `1` to `2`, default `1`. `padding`: pixels around the text, `0` to `32`, default `8`. `font_weight`: `"normal"` (default), `"bold"` or `100` to `900`; bold text stays heavier. `font_size`: pixels, `6` to `40`; unset, terminals match chat text. |

## Command palette

`command_palette` (default `<D-S-p>` on macOS, `<C-S-p>` elsewhere, in every mode) opens a searchable list of commands: workspaces, tabs and panes, threads, config, view and folder commands, and any added below. Type to fuzzy-search; recently used commands come first. `list_down` / `list_up` (default `<C-j>` / `<C-k>`, or the arrows) move through every list, Enter runs or opens a nested list, Backspace in an empty field goes back up a level, and Escape closes it.

**Open terminal at…** takes a path: `~/…`, an absolute path, or one relative to the focused tab's folder. Matching folders are listed as you type (dotfiles only when the name you type starts with `.`); Tab completes the highlighted one. Enter opens a terminal there in a new tab, `open_split_right` (`<D-CR>`) in a split to the right, `open_split_down` (`<D-S-CR>`) in a split below, and `open_new_workspace` (`<A-CR>`) in a new workspace. **New workspace…** and **Open file…** use the same picker.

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

### Removing built-in commands

`heffatron.palette.remove("id")` hides one of the palette's built-in commands. It only leaves the palette: `heffatron.app.command("id")` still runs it, and key bindings to the same action still work, so a command of your own can replace it and call the original.

```lua
-- Replace "Open file…" with one that always starts in ~/notes.
heffatron.palette.remove("tab.file")
heffatron.palette.add({ title = "Open note…", run = function()
  heffatron.ui.pick_path({ prompt = "Open note", base = "~/notes", mode = "file" }, function(path)
    heffatron.app.split({ edge = "right", open = { file = { path = path } } })
  end)
end })
```

An ID that is not a word of letters, digits, `.`, `-` and `_` is a config error with its file and line. The window owns the built-in commands, so an ID it does not have, such as a misspelt one, hides nothing and is not reported. Removed commands come back when the line goes and the config reloads. To leave out a command of your own, delete its `heffatron.palette.add`.

Some commands only appear when they apply, such as **Next tab** with more than one tab; **Command IDs for key bindings…** lists the ones available now, removed ones included. The built-in IDs:

| ID | Command |
| --- | --- |
| `workspace.new` | New workspace… |
| `workspace.new-home` | New workspace in home folder |
| `workspace.new-on-device` | Create workspace on device… |
| `workspace.switch` | Switch workspace… |
| `workspace.rename` | Rename workspace… |
| `workspace.close` | Close workspace |
| `workspace.next`, `workspace.previous` | Next workspace, Previous workspace |
| `heff.open` | Heff: open |
| `heff.clear` | Heff: clear context |
| `tab.terminal` | New terminal |
| `tab.terminal-at` | Open terminal at… |
| `tab.chat` | New chat… |
| `tab.url` | Open URL… |
| `tab.file` | Open file… |
| `tab.markdown` | Preview Markdown… |
| `tab.close` | Close tab |
| `tab.rename` | Rename tab |
| `tab.next`, `tab.previous` | Next tab, Previous tab |
| `pane.split.left`, `.right`, `.up`, `.down` | Split left, right, up, down |
| `pane.move.left`, `.right`, `.up`, `.down` | Move tab left, right, up, down |
| `pane.focus.left`, `.right`, `.up`, `.down` | Focus pane left, right, up, down |
| `pane.swap` | Swap pane with… |
| `pane.equalize` | Equalize splits |
| `thread.go` | Go to thread… |
| `thread.split` | Open thread in split… |
| `thread.stop` | Stop thread |
| `thread.rename` | Rename thread… |
| `thread.archive` | Archive thread |
| `thread.model` | Change model… |
| `thread.copy-id` | Copy thread ID |
| `config.open` | Open init.lua |
| `config.reload` | Reload config |
| `config.run-job` | Run scheduled job… |
| `config.theme` | Switch theme… |
| `config.scheme` | Use light / dark scheme |
| `config.sidebar-side` | Move sidebar to the left / right |
| `config.font-up`, `config.font-down`, `config.font-reset` | Increase, Decrease, Reset font size |
| `view.sidebar` | Show / Hide sidebar |
| `view.hide-sidebar` | Hide sidebar |
| `view.shortcuts` | Keyboard shortcuts |
| `view.command-ids` | Command IDs for key bindings… |
| `folder.copy` | Copy working directory path |
| `folder.reveal` | Reveal in Finder / Show in file manager |

`heffatron.app` mirrors the app actions agents use, with the same fields; it only works while a palette command or a key binding's function runs (or a children function lists):

| | |
|---|---|
| `new_workspace{ folder, name, open, focus, as }` | `open` is `{ terminal = { cwd = "…" } }`, `{ chat = "thread ID" }`, `{ chat = { … } }` for a new thread (below), `{ browser = "https://…" }`, `{ markdown = "notes.md" }` (rendered, with Mermaid diagrams, and redrawn on save) or `{ file = { path = "…", line = 1 } }` |
| `select_workspace{ workspace }`, `rename_workspace{ workspace, name }`, `close_workspace{ workspace }` | `close_workspace` fails while any of its tabs is busy, as `close_tab` does. |
| `open_tab{ workspace or pane, open, focus, as }` | |
| `split{ pane or tab, edge = "left"/"right"/"top"/"bottom", open, focus, as }` | |
| `move_tab{ tab, pane, before }`, `swap_panes{ pane, with }`, `focus{ tab or pane }`, `resize{ pane, ratio }`, `close_tab{ tab }` | `close_tab` fails on a busy tab: a terminal with a program other than its shell in front, or a chat whose turn is working, waiting for approval or asking. Only you can close those, from the window. |
| `type{ tab, text }` | Types into a shell's prompt without pressing Enter. |
| `copy("text")` | Puts text on the clipboard. |
| `command("id")` | Runs one of the command palette's built-in commands, such as `"tab.file"` or `"pane.equalize"`; one that asks for something, such as a path, opens its picker. **Command IDs for key bindings…** in the palette lists every ID. |
| `state()` | Everything on screen, the same whatever has the keyboard. See [The window's state](#the-windows-state). |
| `focused()` | `{ workspace, pane, tab }`: the IDs of the workspace on screen, its focused pane and that pane's open tab. |
| `workspace(id)`, `pane(id)`, `tab(id)`, `thread(id)` | One item from `state()` by ID, or nil. A pane also has its `workspace`, a tab its `pane` and `workspace`, and a thread the `tabs` showing it and their `workspaces`. |

`open = { chat = { prompt, agent, model, folder, title, branch = "…" | worktree = "…" } }` starts a new thread and opens its chat in the tab. Every field is optional:

| | |
|---|---|
| `prompt` | Sent as the thread's first message, which starts it working. |
| `agent`, `model` | As in the model picker; without them, the defaults for new threads. A model alone picks the agent that offers it. |
| `folder` | The folder it works in: its Git checkout, on the branch checked out there, or the folder itself outside Git. Defaults to the new workspace's folder, else the workspace on screen's. |
| `title` | Defaults to the prompt's first line. |
| `branch` | A branch to work on: the checkout already on it, else a new worktree on it. A branch that does not exist yet is made from `folder`'s current branch. |
| `worktree` | An existing checkout to work in, instead of `folder`. Give `branch` or `worktree`, not both. |

```lua
-- A workspace for a fix, with a thread already working on it, without leaving the screen you are on.
heffatron.app.new_workspace({
  folder = "~/code/app",
  open = { chat = { prompt = "Fix the flaky login test", branch = "fix-login", model = "gpt-5" } },
})
```

Nothing here changes the workspace on screen, the keyboard focus or the tab a visible pane shows unless it asks: `focus = true`, `focus{}` or `select_workspace{}`. A tab opened into a pane on screen waits behind the one shown. Every action can name any workspace, pane or tab by ID, on screen or not.

Workspaces, panes and tabs are named by ID (from `state()`), `"active"` for what is on screen, or `"@label"` for something an earlier call in the same command made with `as = "label"`. Folders and files are relative to the workspace on screen; `~/` is your home folder. Changes apply in order after the function returns; one that fails is shown and skipped.

### The window's state

`heffatron.app.state()` returns what the window shows, built from the screen and never from where the keyboard is, so a command gives the same answer from any pane:

| | |
|---|---|
| `mode`, `chord`, `chord_text` | The navigation mode (`"PANES"`), the keys of a chord typed so far (`{ "<C-s>" }`) and how the status bar writes them (`"⌃S"`). |
| `active` | The ID of the workspace on screen. |
| `sidebar` | `{ open, side }`. |
| `workspaces` | In the window's order, each with `id`, `name`, `folder`, `device` (the name of the computer it is on, or nil before the devices are known), `this_device` (true when it is on the computer running this window), `active`, `order` (its place in the sidebar, from 1), `status` (`"idle"`, `"running"`, `"needsApproval"` or `"error"`), `label` and `detail` (the sidebar's summary), `git` and `panes`. |
| a workspace's `panes` | `id`, `area` (`{ x, y, width, height }` in percent), `active_tab` and `tabs`. |
| a pane's `tabs` | `id`, `kind` (`"terminal"`, `"editor"`, `"chat"` or `"browser"`), `active`, `title` (as its tab shows it), `name` (one you gave it), `status` (its dot: `"working"`, `"attention"`, `"failed"`, `"done"` or nil), `program` (a terminal's foreground program, such as `"nvim"`), `cwd` (a terminal's folder), `thread`, `url` and `file`. |
| `threads` | Every thread: `id`, `title`, `status`, `status_text`, `working`, `needs_you`, `approvals`, `agent`, `model`, `effort`, `branch`, `worktree`, `repo`, `archived`, `parent`, `subthreads` (IDs), `created`, `status_since`, `error` and `git`. |
| `git` | A folder's Git state once the window has looked it up, else nil: `branch`, `detached`, `base`, `ahead`, `files_changed`, `added`, `removed`, `untracked` and `pr` (`{ number, url, state }`). |

## Status bar, title band, tooltip and chat card

The status bar, the title band, the workspace tooltip, the chat card and the sidebar's workspace entries are drawn by Lua, made with this API before `init.lua` runs. Each built-in piece is kept in `heffatron.ui.defaults`, so you can put it back or build on it.

```lua
local defaults = heffatron.ui.defaults
heffatron.statusbar.left = {
  function(state) return { text = state.mode, style = "pill", bg = "accent", fg = "#000000", bold = true } end,
  defaults.location,                                   -- workspace > folder
  function(state)
    local tab = heffatron.app.tab(heffatron.app.focused().tab)
    if tab and tab.program then return { { icon = "\u{e795}", fg = "green" }, " " .. tab.program } end
  end,
}
heffatron.statusbar.right = {                           -- the first is right-most
  defaults.chord,
  function(state)
    local busy = 0
    for _, thread in ipairs(state.threads) do if thread.working then busy = busy + 1 end end
    if busy > 0 then return { icon = "spinner", text = busy .. " working", style = "pill", fg = "warning" } end
  end,
}
```

The title band, shown on macOS when `heffatron.titlebar.layout = "band"`, takes the same segments in `heffatron.titlebar.left` (after the window buttons), `.center` (centred in the window) and `.right` (the first is right-most). By default only `center = { defaults.title }`, the workspace's name, is set. Setting `heffatron.titlebar = { … }` whole resets the sides and `layout` it leaves out; empty space in the band drags the window.

```lua
heffatron.titlebar = {
  layout = "band",
  left = { heffatron.ui.defaults.mode },
  center = { heffatron.ui.defaults.location },
  right = { heffatron.ui.defaults.chord },
}
```

The bar above the sidebar's workspaces is `heffatron.sidebar_header.left` and `.right`, also lists of segments. By default it is `right = { defaults.hide_sidebar, defaults.new_workspace }`: buttons drawn with `style = "button"` that run the palette commands `view.hide-sidebar` and `workspace.new-home`.

```lua
local ui = heffatron.ui
heffatron.sidebar_header.right = {
  heffatron.ui.defaults.hide_sidebar,
  heffatron.ui.defaults.new_workspace,
  ui.part():icon("terminal"):style("button"):tooltip("Terminal in a new pane")
    :on_click(function() heffatron.app.split({ edge = "right", open = { terminal = { cwd = "~" } } }) end),
}
```

Each side is a list of segments, or functions that take the window's state and return one (nil shows nothing). Functions run again whenever anything in the state changes, so keep them quick; `heffatron.git` is refused while drawing. The defaults are `left = { defaults.mode, defaults.location }` and `right = { defaults.chord }`.

A segment is a string, a part, or a list of parts. A part is a table of:

| | |
|---|---|
| `text` | Its text. |
| `icon` | A Nerd Font glyph (`"\u{e0a0}"`; the symbols are bundled), or one of `chevron-right folder folder-plus plus minus panel-left git-branch git-commit git-pull-request spinner question shield-alert circle-alert info terminal message globe bot check x clock dot`. |
| `fg`, `bg` | A theme colour name from `heffatron.colors`, such as `"accent"` or `"green"`, or `"#rrggbb"`. |
| `style` | `"pill"`, `"badge"` (an outlined pill), `"mode"` (like the mode), `"keys"` (like a chord), `"code"` (monospace) or `"button"` (a square button for an icon, as in the sidebar's header). |
| `bold`, `small`, `grow` | `grow` takes the free width, as a sub-thread's title does. |
| `tooltip` | What shows while the pointer rests on it: text, a list of rows (as a card's, so they can have icons, colours, pills and tooltips of their own), or a function returning either, run only when the tooltip opens. |
| `link`, `thread` | A web address, or a thread's chat, it opens when clicked. |
| `on_click` | Makes it a button, with the pointing-hand cursor and a hover highlight: a function run when it is clicked, with `{ button, shift, ctrl, alt, meta }` (`button` is `"left"`, `"middle"` or `"right"`; right clicks come here only without a `menu`). |
| `menu` | A native menu shown on a right click: a list of `{ title, run }` items, `{ title, children }` submenus and `"separator"`, each also taking `enabled = false` and `checked = true`, or a function returning one, run when the menu opens. |

A part can also list parts to run together, such as `{ { text = "+3", fg = "green" }, " ", { text = "−1", fg = "red" } }`. A segment or part that fails shows its error in red in its place.

```lua
heffatron.ui.workspace_tooltip = function(ws)
  local rows = { { { icon = "folder" }, { text = ws.folder, style = "code" } } }
  for _, pane in ipairs(ws.panes) do
    for _, tab in ipairs(pane.tabs) do
      if tab.program then rows[#rows + 1] = { { icon = "terminal" }, tab.program .. " in " .. tab.cwd } end
    end
  end
  return rows
end

heffatron.ui.chat_card = function(thread)
  local rows = heffatron.ui.defaults.git_rows(thread.git)   -- branch, changes, pull request
  table.insert(rows, 1, { { icon = "bot" }, { text = thread.agent .. " · " .. (thread.model or "default"), style = "pill" } })
  return rows
end
```

Both get one item from `state()` (a workspace, or a thread with its `tabs` and `workspaces`) and return a list of rows; no rows hides the card. A row is a segment, with these fields beside its parts: `style = "heading"` starts a section whose following `thread` rows are listed under it, as the sub-threads are; `style = "code"` sets it in monospace; `indent` lines it up with the text after the icons above; `separator` draws a line above it; and `tooltip`, `link`, `thread`, `on_click` and `menu` work as on a part. `defaults.git_rows(git)` gives the built-in branch, changes and pull request rows.

`heffatron.ui.workspace_row` draws each workspace's entry in the sidebar from the same workspace, as rows: by default a heading row with its name, a `code` row with its folder's name, and its status (`{ icon = "dot" }` in the status colour, `ws.label`, then `ws.detail`). `ws.device` names the computer the workspace is on and `ws.this_device` is true when that is this one, for marking another device's workspaces. Clicking the entry still shows the workspace, double-clicking renames it, and right-clicking shows Rename and Close; a `menu` on a row or part inside lists its items below those.

```lua
heffatron.ui.workspace_row = function(ws)
  return heffatron.ui.defaults.workspace_row(ws)
    :row(heffatron.ui.row(heffatron.ui.part("#" .. ws.order):style("pill")))
end
```

### Builders, clicks and menus

`heffatron.ui.part`, `.row`, `.card` and `.menu` build the same tables with methods, each setting one field and returning the item, so the two forms mix freely; the built-in pieces in `heffatron.ui.defaults` are written this way.

```lua
local ui = heffatron.ui
heffatron.statusbar.right = {
  heffatron.ui.defaults.chord,
  function()
    local ws = heffatron.app.workspace(heffatron.app.focused().workspace)
    if not (ws and ws.git) then return nil end
    return ui.part(ws.git.branch):icon("git-branch"):style("pill")
      :tooltip(ui.card()
        :heading("Changes")
        :row(ui.row(ui.part("+" .. ws.git.added):fg("green"), " ", ui.part("−" .. ws.git.removed):fg("red")))
        :separator()
        :row(ui.row(ui.part("Changed files"):icon("folder")):tooltip(function() return "worked out when it opens" end)))
      :on_click(function(event)
        heffatron.app.open_tab({ workspace = ws.id, open = { terminal = { cwd = ws.folder } } })
      end)
      :menu(ui.menu()
        :item("Copy branch name", function() heffatron.app.copy(ws.git.branch) end)
        :item("Start a chat here", function()
          heffatron.ui.input({ prompt = "Prompt" }, function(prompt)
            heffatron.app.open_tab({ workspace = ws.id, open = { chat = { prompt = prompt, folder = ws.folder } } })
          end)
        end)
        :separator()
        :submenu("Diffs", ui.menu()
          :item("Inline", function() end, { checked = true })
          :item("Side by side", function() end, { checked = false })))
  end,
}
```

| | |
|---|---|
| `ui.part(text)` | `:text :icon :fg :bg :style :bold :small :grow :tooltip :link :thread :on_click :menu`, and `:add(parts…)` to run parts after its text. |
| `ui.row(parts…)` | `:style :indent :separator :tooltip :link :thread :on_click :menu :add(parts…)`. |
| `ui.card(rows)` | `:row(row)`, `:rows(list)`, `:heading(parts…)` and `:separator()`, which draws a line above the next row. Return one from `workspace_tooltip` or `chat_card`, or give it to `:tooltip`. |
| `ui.menu(items)` | `:item(title, run, { enabled, checked })`, `:submenu(title, menu, { enabled })` and `:separator()`. |

`on_click`, menu items and tooltip functions run like a key binding's function: they can use `heffatron.app`, `heffatron.git` and the palette steps below, which open the palette. A click on something drawn before the bar last changed may be refused; click again.

## Commands with several steps

A palette command can ask for something and carry on with the answer. Each of these is the last thing a function asks for: it shows its step once the function's changes are made, and calls the function you give it with the answer, which may change the window, ask the next step, or both.

| | |
|---|---|
| `heffatron.ui.input({ prompt, placeholder, default }, function(text) … end)` | A text field. |
| `heffatron.ui.pick_path({ prompt, placeholder, default, base, mode }, function(path) … end)` | The palette's folder picker (`mode = "dir"`, the default) or file picker (`"file"`); the path is absolute and exists. `base` is where relative paths start, else the focused tab's folder. |
| `heffatron.ui.list({ prompt, placeholder, children })` | A list of palette commands, `children` as in `heffatron.palette.add`. |
| `heffatron.git.branches(dir)` | The repository's local and remote-tracking branches: `name`, `ref`, `remote`, `current` and `checkout` (the folder that has it checked out, or nil). Never contacts a remote. |
| `heffatron.git.worktrees(dir)` | Its checkouts, the main one first: `path`, `head`, `branch`, `detached`, `bare`, `locked` and `main`. |

A relative `dir` is in the workspace on screen. Escape at any step ends the command. This command, which is an example and not built in, picks a project, then one of its checkouts or a new branch, then a prompt, and opens a workspace with a chat working on it:

```lua
local function start_chat(folder, where)
  heffatron.ui.input({ prompt = "Prompt", placeholder = "What should the agent do?" }, function(prompt)
    local chat = { prompt = prompt, folder = folder, agent = "claude" }
    if where.worktree then chat.worktree = where.worktree else chat.branch = where.branch end
    heffatron.app.new_workspace({
      folder = where.worktree or folder,
      name = where.branch or prompt:sub(1, 30),
      open = { chat = chat },
      focus = true,
    })
  end)
end

heffatron.palette.add({
  title = "Start work…",
  run = function()
    heffatron.ui.pick_path({ prompt = "Project", base = "~/code" }, function(folder)
      local choices = {}
      for _, tree in ipairs(heffatron.git.worktrees(folder)) do
        choices[#choices + 1] = {
          title = tree.branch or tree.path,
          description = tree.path,
          run = function() start_chat(folder, { worktree = tree.path }) end,
        }
      end
      choices[#choices + 1] = {
        title = "New branch…",
        run = function()
          heffatron.ui.input({ prompt = "Branch", default = "work/" }, function(branch)
            start_chat(folder, { branch = branch })
          end)
        end,
      }
      heffatron.ui.list({ prompt = "Checkout", children = choices })
    end)
  end,
})
```

## Devices

Every computer running heffatron2000 evaluates the same config, twice: its daemon keeps the agent settings and the jobs addressed to it, and each window keeps the theme, keys, palette and status bar. Two more files narrow settings to fewer places:

- **`devices/<name>.lua`** runs after init.lua only on the computer called `<name>`, as `heffatron.device.name` gives it. It belongs in the folder's Git repository, so you can change one computer's settings from another, such as executable paths or a smaller font on the laptop.
- **`local.lua`** runs last and is listed in the folder's `.gitignore`, for experiments and anything that must not leave this computer.

The config folder is a Git repository, and your devices share it through Git with no server: each daemon serves its config folder to the others in its group, and Git reaches it at `ht2://DEVICE/config`. The daemon makes the folder a repository with a first commit when it is not one already; a folder inside another repository, such as a dotfiles checkout, is left to that repository. On a new device, `ht2 config clone` replaces the starter config with a clone of the home daemon's (or `ht2 config clone DEVICE` of another's), keeping the old folder beside it; from then on the usual `git commit`, `git push` and `git pull` move changes, and each daemon reloads the files when a pull or push changes them. A push updates the other device's files only when it has no uncommitted edits there. Any device in the group can fetch; only devices paired with full scope can push, since a pushed job can run on every device. A GitHub or other remote can be added beside `origin` for an offsite copy; keep it private.

A computer's name is its host name, without `.local` on macOS; set `HT2_DEVICE_NAME` in the daemon's environment to choose another. The same name shows in `ht2 devices`.

An iPhone or iPad has no config folder of its own. It runs a copy of its primary computer's, which it fetches each time that daemon connects and whenever init.lua reloads there, so edit the config on a computer. It runs as a client with `heffatron.device.os` `"ios"`, the name it paired as, and no capabilities, so `if heffatron.device.os == "ios" then heffatron.font_scale = 1.2 end` changes only phones and tablets. `local.lua` is not copied.

For a one-off difference, test `heffatron.device` in init.lua, such as `if heffatron.device.capabilities.browser then … end`.

## Scheduled jobs

```lua
-- Every weekday at 09:00, start a thread in a workspace of its own, without taking focus.
heffatron.schedule.add({
  name = "Morning triage",
  on = "laptop",
  at = "09:00",
  days = "weekdays",
  run = function(job)
    heffatron.app.new_workspace({
      folder = "~/code/app", name = "Triage " .. job.at:sub(1, 10), focus = false,
      open = { chat = { prompt = "Triage the issues opened since yesterday." } },
    })
  end,
})
heffatron.schedule.add({ name = "Pull", on = { "pi", "laptop" }, every = "30m", run = function() … end })
```

| | |
|---|---|
| `name` | Shown in errors and the palette; each job needs its own. |
| `on` | Required: the computer it runs on, by its `heffatron.device.name`, a list of them, or `"all"`. A job without it is a config error, so a job always says where it runs. A name that matches no computer yet is kept for when one joins. |
| `at` | A time of day, `"09:00"`, or a list of them, `{ "09:00", "17:30" }`. |
| `every` | Instead of `at`: minutes or hours, such as `"15m"` or `"2h"`, counted from midnight, so `"45m"` runs at 00:00, 00:45 … 23:15. |
| `days` | `"daily"` (default), `"weekdays"`, `"weekends"`, or a list such as `{ "mon", "fri" }`. |
| `catch_up` | `false` skips a run missed while the computer slept, instead of running it on waking. Default `true`. |
| `run` | The function, called with `{ name, at }` (`at` is when it fell due, `"YYYY-MM-DD HH:MM"`). It can do anything a key binding's function can, such as `heffatron.app` changes and palette steps. |

Times are local. Jobs run in heffatron2000's daemon, so they run with no window open, and their workspace changes are there when you next open one. A run missed while the computer slept happens once when it wakes, however many it missed, unless the job sets `catch_up = false`; runs while the daemon was stopped are skipped. Jobs change when the config reloads. **Run scheduled job…** in the palette lists every job with its computers, and runs one addressed to this computer now, to try it. An error in a job is shown with its name in an open window and written to `daemon.log` in the app's data folder. Palette steps a job asks for, such as `heffatron.ui.input`, need a window and are skipped without one.

## Navigation modes

Modes nest WORKSPACES > PANES > widget (CHAT, TERMINAL, BROWSER) > PROMPT. `enter` moves down a level and `back` moves up; the mode follows focus, so clicking into the chat box puts you in PROMPT. Enter on a button, link or field keeps its normal meaning. Escape goes to the terminal (for Neovim and shells), so `back` in TERMINAL is Shift+Escape.

A browser tab works like a chat: in BROWSER mode the app has the keyboard, so `j`, `k`, `gg` and the other browser keys scroll and drive the page. `enter`, or clicking the page, gives the page the keyboard so you can type into it; that is PROMPT mode, as is the address bar, and `back` (Escape) returns to BROWSER mode. While the page has the keyboard it keeps keys it can type: it gives up only PROMPT bindings that start with Ctrl, Alt or Cmd, Escape or a function key, and the rest of such a chord is typed in the app. Scrolling moves the page, or the panel under the middle of the view on sites that scroll one. The current mode is shown in the status bar. Going back into WORKSPACES while the sidebar is closed pops it out over the panes until you go back down.

With `heffatron.panes_mode = false` there is no PANES mode: `enter` from a workspace goes straight into its focused tab's widget, `back` from a widget goes straight to the workspaces, and pane actions such as `pane_left` move into the next pane's widget, so you type into a terminal straight away. Pane actions bound in a widget's mode, such as a tmux-style `<C-s>h`, always do that.

## Key bindings

```lua
heffatron.keymap.set("", "<C-s>h", "pane_left")              -- every mode
heffatron.keymap.set({ "c", "p" }, " ff", function()           -- Space f f in CHAT or PANES
  heffatron.app.command("tab.file")
end, { desc = "Open file" })
heffatron.keymap.del("c", "gg")                              -- free "g" for something else
```

`mode` is one letter, a list of them, or `""` for every mode: `w` WORKSPACES, `p` PANES, `c` CHAT, `t` TERMINAL, `i` PROMPT, `b` BROWSER, `s` SEARCH (the chat's find box) and `l` LIST (the command palette and its pickers).

`keys` is any number of keys in Vim notation. Each character is a key, and an upper-case letter is Shift and that letter, so `"gG"` is g then Shift+G. `<C-x>` is Ctrl, `<A-x>` or `<M-x>` Alt, `<D-x>` Cmd and `<S-x>` Shift; modifiers combine, as in `<D-S-p>`, and a letter after one ignores its case, so `<C-S>` is Ctrl+S and Ctrl+Shift+S is `<C-S-s>`. Named keys are `<CR>` `<Esc>` `<Tab>` `<Space>` `<BS>` `<Del>` `<Up>` `<Down>` `<Left>` `<Right>` `<Home>` `<End>` `<PageUp>` `<PageDown>` `<F1>`…`<F12>`, `<lt>` for `<` and `<Bar>` for `|`.

`action` is a built-in action's name, from the table below, or a Lua function. A function can change the window with `heffatron.app` and run palette commands with `heffatron.app.command`. `opts.desc` names the binding in the palette's **Keyboard shortcuts** list.

In each mode the bindings form a tree, and only whole chords run something: a chord cannot be the start of another in the same mode, so binding `<C-s>` and `<C-s>h` together is a config error naming both. Setting the same keys again replaces a binding; `heffatron.keymap.del` removes one. The app's own bindings below are made with this same API before `init.lua` runs, so you can replace or delete any of them.

Typing the start of a chord shows the keys so far at the right of the status bar and waits for the next key, for ever unless `heffatron.chord_timeout` is set. Escape cancels a chord. When the next key continues no chord, the held keys go where they would have gone without it, as in Vim: into the terminal or text field you were typing in.

| Action | Default | |
|---|---|---|
| `next_workspace`, `previous_workspace` | `j`, `k` | WORKSPACES |
| `pane_left/down/up/right` | `h j k l` | PANES: move focus |
| `move_pane_left/down/up/right` | `H J K L` | PANES: split the tab off in that direction, or move a lone tab into the next group |
| `split_left/down/up/right` | `<C-h>/<C-j>/<C-k>/<C-l>` | PANES: split the focused pane |
| `previous_tab`, `next_tab` | `y`, `o` | PANES |
| `rename_tab` | none | Edit the open tab's name in its tab bar; Enter saves, Escape cancels, and an empty name restores the automatic one. Bind it in the modes you want, such as `set("p", "r", "rename_tab")` or `set("", "<A-r>", "rename_tab")` for every mode. The tab's right-click menu and the command palette also rename tabs |
| `chat_down`, `chat_up` | `j`, `k` | CHAT: scroll one line |
| `chat_half_down`, `chat_half_up` | `d`, `u`, and `<C-d>`, `<C-u>` | CHAT: scroll half a screen |
| `chat_page_down`, `chat_page_up` | `<C-f>`, `<C-b>` | CHAT: scroll a screen |
| `chat_next_message`, `chat_previous_message` | `]]`, `[[` | CHAT: put the next or previous message at the top |
| `chat_top`, `chat_bottom` | `gg`, `G` | CHAT: jump to the start or end |
| `chat_search`, `chat_search_backward` | `/`, `?` | CHAT: search forward or backward (SEARCH mode). Enter jumps to the match, Escape cancels; capitals make it case-sensitive |
| `chat_next_match`, `chat_previous_match` | `n`, `N` | CHAT: repeat the last search in the same or opposite direction |
| `copy_message` | `<D-c>` | CHAT: in a message's right-click menu |
| `browser_down`, `browser_up`, `browser_left`, `browser_right` | `j`, `k`, `h`, `l` | BROWSER: scroll one line |
| `browser_half_down`, `browser_half_up` | `d`, `u`, and `<C-d>`, `<C-u>` | BROWSER: scroll half a screen |
| `browser_page_down`, `browser_page_up` | `<C-f>`, `<C-b>` | BROWSER: scroll a screen |
| `browser_top`, `browser_bottom` | `gg`, `G` | BROWSER: jump to the start or end of the page |
| `browser_back`, `browser_forward`, `browser_reload` | `H`, `L`, `r` | BROWSER: as the bar's buttons |
| `browser_address` | `o` | BROWSER: edit the address (PROMPT mode); Enter goes there |
| `browser_copy_url` | `yy` | BROWSER: copy the page's address |
| `browser_zoom_in`, `browser_zoom_out`, `browser_zoom_reset` | `<D-=>`, `<D-->`, `<D-0>` | BROWSER and PROMPT: zoom the page |
| `browser_search`, `browser_search_backward` | `/`, `?` | BROWSER: find in the page (SEARCH mode). Enter finds, Escape cancels; capitals make it case-sensitive |
| `browser_next_match`, `browser_previous_match` | `n`, `N` | BROWSER: repeat the last find in the same or opposite direction |
| `browser_hints` | `f` | BROWSER: label the visible links, buttons and fields; type a label to click one, or to type into a field (PROMPT mode). Escape cancels. Style them with `heffatron.colors.hint`, `hint_fg` and `hint_border` |
| `prompt_send` | `<CR>` | PROMPT |
| `enter` | `<CR>` | WORKSPACES, PANES, CHAT, BROWSER: go down a level |
| `back` | `<Esc>`; `<S-Esc>` in TERMINAL | PANES, CHAT, PROMPT, BROWSER, TERMINAL: go up a level |
| `command_palette` | `<D-S-p>` | All modes: open or close the command palette |
| `heff` | `<D-;>` | All modes, terminals included: open or close Heff |
| `new_workspace` | `<D-n>` | All modes: new workspace in your home folder |
| `new_tab`, `close_tab` | `<D-t>`, `<D-w>` | All modes, terminals included: open a terminal tab, close the focused tab. Closing a busy tab asks first (see below). On Windows, `<C-w>` typed in a terminal with a program running goes to that program instead |
| `new_terminal_tab`, `new_chat_tab`, `new_browser_tab` | none | Open a tab in the focused pane: a terminal where the focused tab is (as `new_tab`), a chat on the default agent in the focused tab's folder, or a browser tab on the home page. Bind them in the modes you want, such as `set("", "<A-c>", "new_chat_tab")` |
| `list_down`, `list_up` | `<C-j>`, `<C-k>` | LIST: move through the list |
| `open_split_right`, `open_split_down`, `open_new_workspace` | `<D-CR>`, `<D-S-CR>`, `<A-CR>` | LIST: where a path picker opens the path |

Defaults shown with `D-` (Cmd) use `C-` (Ctrl) on Windows and Linux.

Closing a busy tab asks you to confirm first, whichever way you close it: `close_tab`, the tab's right-click menu, **Close Tabs to the Right**, the palette, or closing its workspace. A tab is busy when it is a terminal with a program other than the shell in front (the program the tab is named after), or a chat whose turn is working, waiting for approval or asking a question. App actions, Heff and `heffatron.app` never close a busy tab; they fail with an error saying why.

On Windows only, `<C-w>` typed in a terminal whose shell has a program in front, such as Neovim, goes to that program instead of running `close_tab`; at an idle prompt it closes the tab as usual. On macOS (`<D-w>`) and Linux it always closes the tab.

## Heff

Heff is a meta-agent for heffatron2000 itself. Press Cmd+; (the `heff` action) anywhere in the app to open its floating prompt, ask it to arrange workspaces, panes and tabs, open terminals, pages or files, start threads on any agent and model, or message threads; press it again or Escape to hide it. Heff can start a thread in its own worktree on a branch you name, such as one for a pull request, and put it in a new workspace in that worktree in one step; it can move a chat to another pane or workspace, and close any workspace or tab you ask it to, except a busy one (a terminal running a program, or a chat mid-turn), which only you can close. Heff is one conversation that survives restarts and never appears as a thread or tab. When a request only needs actions, Heff acts and its window closes by itself.

In a group of devices, Heff runs on the home daemon (`ht2 home DEVICE`) and every device's window opens that one conversation. Each of its app actions can name a `device`; one that names none applies to the device whose window you asked from. Each device checks the actions sent to it by the same rules, in its own workspaces, with paths relative to its own home folder. `new_thread` works only on the home daemon; elsewhere Heff opens a chat with `{ chat = { prompt = … } }`, whose prompt is your first message. Heff's own tool calls always run on the home daemon.

Heff types into, and can run commands in, only the terminals it opened itself, never yours. Its own tool calls still need your approval, which arrives as a notification in the `heffatron.notifications` corner. Heff's context is cleared only after you confirm, whether you or Heff asked.
