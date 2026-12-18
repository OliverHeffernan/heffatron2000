-- Keyboard shortcuts. init.lua loads this file with require("keymap").
--
-- The app's own bindings are made with this same API before init.lua runs; the command
-- palette's "Keyboard shortcuts" lists them all. Set the same keys again to replace one,
-- or remove one with heffatron.keymap.del.
--
--   heffatron.keymap.set(mode, keys, action, { desc = "..." })
--   heffatron.keymap.del(mode, keys)
--
-- mode: one letter, a list of them such as { "c", "t" }, or "" for every mode.
--   w WORKSPACES   p PANES   c CHAT   t TERMINAL   i PROMPT   b BROWSER
--   s SEARCH (the chat's find box)   l LIST (the command palette and its pickers)
-- keys: Vim notation, any number of keys. Each character is a key, and an upper-case
--   letter is Shift and that letter. <C-x> is Ctrl, <A-x> or <M-x> Alt, <D-x> Cmd and
--   <S-x> Shift; named keys are <CR> <Esc> <Tab> <Space> <BS> <Del> <Up> <Down> <Left>
--   <Right> <Home> <End> <PageUp> <PageDown> <F1>..<F12> <lt> (<) and <Bar> (|).
--   Examples: "<C-s>h", " ff", "gg", "G", "<D-S-p>".
-- action: a built-in action's name, or a Lua function. Inside a function,
--   heffatron.app.<action>{...} changes the window and heffatron.app.command("id") runs
--   one of the command palette's commands.
--
-- In each mode the bindings form a tree: one chord cannot be the start of another, so
-- binding "<C-s>" and "<C-s>h" in the same mode is an error. Keys that start a chord wait
-- for the next key, shown at the right of the status bar; keys that end up matching no
-- chord go where they would have gone without it, as in Vim. Escape cancels a chord.
--
-- heffatron.chord_timeout = 1000   -- give up on a chord after a second (default: wait)
-- heffatron.panes_mode = false     -- skip PANES mode: Enter and Escape go straight
--                                  -- between the workspaces and the pane's own mode

local set = heffatron.keymap.set

-- tmux-style: Ctrl+S, then h/j/k/l, moves between panes from any mode.
-- set("", "<C-s>h", "pane_left")
-- set("", "<C-s>j", "pane_down")
-- set("", "<C-s>k", "pane_up")
-- set("", "<C-s>l", "pane_right")

-- Space, f, f in CHAT or PANES mode opens the file picker.
-- set({ "c", "p" }, " ff", function() heffatron.app.command("tab.file") end, { desc = "Open file" })
