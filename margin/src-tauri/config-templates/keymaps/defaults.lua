-- The built-in key bindings. The app runs this file before init.lua, through the same
-- heffatron.keymap.set that init.lua uses, so init.lua can replace or delete any of them.
-- `mod` is "D" (Cmd) on macOS and "C" (Ctrl) elsewhere.
local mod = ...
local set = heffatron.keymap.set
local function m(key) return "<" .. mod .. "-" .. key .. ">" end

-- All modes
set("", m("S-p"), "command_palette")
set("", m(";"), "heff")
set("", m("n"), "new_workspace")
set("", m("t"), "new_tab")
set("", m("w"), "close_tab")

-- Going down a level, and back up
set({ "w", "p", "c" }, "<CR>", "enter")
set({ "p", "c", "i", "b" }, "<Esc>", "back")
set("t", "<S-Esc>", "back")

-- WORKSPACES
set("w", "j", "next_workspace")
set("w", "k", "previous_workspace")

-- PANES
set("p", "h", "pane_left")
set("p", "j", "pane_down")
set("p", "k", "pane_up")
set("p", "l", "pane_right")
set("p", "H", "move_pane_left")
set("p", "J", "move_pane_down")
set("p", "K", "move_pane_up")
set("p", "L", "move_pane_right")
set("p", "<C-h>", "split_left")
set("p", "<C-j>", "split_down")
set("p", "<C-k>", "split_up")
set("p", "<C-l>", "split_right")
set("p", "y", "previous_tab")
set("p", "o", "next_tab")

-- CHAT
set("c", "j", "chat_down")
set("c", "k", "chat_up")
set("c", "d", "chat_half_down")
set("c", "u", "chat_half_up")
set("c", "gg", "chat_top")
set("c", "G", "chat_bottom")
set("c", "/", "chat_search")
set("c", "?", "chat_search_backward")
set("c", "n", "chat_next_match")
set("c", "N", "chat_previous_match")
set("c", m("c"), "copy_message")

-- PROMPT
set("i", "<CR>", "prompt_send")

-- LIST: the command palette and its path pickers
set("l", "<C-j>", "list_down")
set("l", "<C-k>", "list_up")
set("l", m("CR"), "open_split_right")
set("l", m("S-CR"), "open_split_down")
set("l", "<A-CR>", "open_new_workspace")
