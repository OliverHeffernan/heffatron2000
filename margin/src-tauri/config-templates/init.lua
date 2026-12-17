-- heffatron2000 config. This file runs on startup and again whenever any file in
-- this folder changes. Each run starts from the built-in defaults, so removing a
-- line removes its setting.
--
-- API
--   heffatron.scheme = "dark" | "light"      base for any colour left unset
--   heffatron.colors.<name> = "#rrggbb"      interface and syntax colours
--   heffatron.terminal.<name> = "#rrggbb"    terminal palette
--   heffatron.keymap.set(mode, keys, action) e.g. heffatron.keymap.set("", "<C-s>h", "pane_left")
--   heffatron.keymap.del(mode, keys)         remove a binding, built-in ones included
--   heffatron.chord_timeout = 1000           give up on an unfinished chord (default: wait)
--   heffatron.panes_mode = false             no PANES mode between workspaces and widgets
--   heffatron.agent = "codex" | "claude" | "amp"  default agent for new threads
--   heffatron.model = "name"                 default model for that agent
--   heffatron.executables.<agent> = "path"   CLI executable when not on PATH
--   heffatron.sidebar = "left" | "right"
--   heffatron.font_scale = 1.1               text size multiplier, 0.5 to 2
--   heffatron.fonts = { ui = "Inter", mono = "Fira Code", terminal = "Menlo" }
--                                            installed fonts to use; bundled ones fill gaps
--   heffatron.chat_full_width = true         chat fills its pane instead of 820px
--   heffatron.heff = { agent = "claude", model = "name" }  Heff's own agent and model
--   heffatron.notifications = "bottom-right" corner for notifications (or top-left, ...)
--   heffatron.system_notifications = false   no OS notifications when chats finish or need you
--   heffatron.config_dir                     this folder
--   heffatron.palette.add({ title, description, run | children })
--                                            a command palette command
--   heffatron.app.split({ edge = "right" })  inside run: change the window, like
--                                            app actions (see CONFIG.md)
--   require("themes.dark") / dofile("x.lua") load other files from this folder
--
-- Unknown names and invalid values are errors reported with their file and line;
-- the last working config stays active until they are fixed.
--
-- Colours: bg panel code hover fg muted faint border accent green red warning
--   focus input-focus syntax-keyword syntax-string syntax-number syntax-function
--   syntax-comment canvas (the window behind the panes; unset, derived from bg)
-- Terminal: background foreground cursor selectionBackground black red green
--   yellow blue magenta cyan white brightBlack brightRed brightGreen brightYellow
--   brightBlue brightMagenta brightCyan brightWhite
-- Key bindings: keymap.lua explains modes, Vim key notation and chords; the command
--   palette's "Keyboard shortcuts" lists every binding.

-- Active theme. Other themes are in themes/; copy one to make your own.
require("themes.dark")

-- Keyboard shortcuts: your own bindings and changes to the built-in ones.
require("keymap")

-- Agents. heffatron.agent and heffatron.model are the defaults for new threads;
-- leave them unset to use the first agent and the CLI's own default model.
-- heffatron.agent = "claude"
-- heffatron.model = "opus"
-- heffatron.executables.codex = "/full/path/to/codex"   -- when it is not on PATH

-- heffatron.sidebar = "right"
-- heffatron.font_scale = 1.2
-- heffatron.fonts.mono = "Fira Code"

-- Command palette (cmd+shift+p). Your own commands:
-- heffatron.palette.add({ title = "Projects", children = {
--   { title = "heffatron", run = function()
--     heffatron.app.split({ edge = "right", open = { terminal = { cwd = "~/code" } } })
--   end },
-- } })
