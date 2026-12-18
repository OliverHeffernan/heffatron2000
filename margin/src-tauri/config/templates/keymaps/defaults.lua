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
set({ "w", "p", "c", "b" }, "<CR>", "enter")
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
set("c", "<C-d>", "chat_half_down")
set("c", "<C-u>", "chat_half_up")
set("c", "<C-f>", "chat_page_down")
set("c", "<C-b>", "chat_page_up")
set("c", "]]", "chat_next_message")
set("c", "[[", "chat_previous_message")
set("c", "gg", "chat_top")
set("c", "G", "chat_bottom")
set("c", "/", "chat_search")
set("c", "?", "chat_search_backward")
set("c", "n", "chat_next_match")
set("c", "N", "chat_previous_match")
set("c", m("c"), "copy_message")

-- BROWSER: the app has the keyboard. Enter, or clicking the page, gives the page the
-- keyboard, in PROMPT mode; Escape there comes back.
set("b", "j", "browser_down")
set("b", "k", "browser_up")
set("b", "h", "browser_left")
set("b", "l", "browser_right")
set("b", "d", "browser_half_down")
set("b", "u", "browser_half_up")
set("b", "<C-d>", "browser_half_down")
set("b", "<C-u>", "browser_half_up")
set("b", "<C-f>", "browser_page_down")
set("b", "<C-b>", "browser_page_up")
set("b", "gg", "browser_top")
set("b", "G", "browser_bottom")
set("b", "H", "browser_back")
set("b", "L", "browser_forward")
set("b", "r", "browser_reload")
set("b", "o", "browser_address")
set("b", "yy", "browser_copy_url")
set("b", "f", "browser_hints")
set("b", "/", "browser_search")
set("b", "?", "browser_search_backward")
set("b", "n", "browser_next_match")
set("b", "N", "browser_previous_match")
-- Also while typing in the page.
set({ "b", "i" }, m("="), "browser_zoom_in")
set({ "b", "i" }, m("-"), "browser_zoom_out")
set({ "b", "i" }, m("0"), "browser_zoom_reset")

-- PROMPT
set("i", "<CR>", "prompt_send")

-- LIST: the command palette and its path pickers
set("l", "<C-j>", "list_down")
set("l", "<C-k>", "list_up")
set("l", m("CR"), "open_split_right")
set("l", m("S-CR"), "open_split_down")
set("l", "<A-CR>", "open_new_workspace")
