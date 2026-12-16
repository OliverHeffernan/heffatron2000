-- Keyboard shortcuts for Windows and Linux. init.lua loads this file with require("keymap").
-- Every action is listed with its key; change a key here, or delete a line to use the
-- app's built-in default. Keys: modifiers ctrl, shift, alt, meta (cmd) joined with +,
-- then a letter, digit, symbol, space, enter, escape, tab, up, down, left or right.
-- Separate keys with spaces for a sequence, such as "g g".
local set = heffatron.keymap.set

-- All modes
set("command_palette", "ctrl+shift+p")
set("heff", "ctrl+;")
set("new_workspace", "ctrl+n")
set("new_tab", "ctrl+t")
set("close_tab", "ctrl+w")
set("enter", "enter")
set("back", "escape")
set("terminal_back", "shift+escape")

-- WORKSPACES
set("next_workspace", "j")
set("previous_workspace", "k")

-- PANES
set("pane_left", "h")
set("pane_down", "j")
set("pane_up", "k")
set("pane_right", "l")
set("move_pane_left", "shift+h")
set("move_pane_down", "shift+j")
set("move_pane_up", "shift+k")
set("move_pane_right", "shift+l")
set("split_left", "ctrl+h")
set("split_down", "ctrl+j")
set("split_up", "ctrl+k")
set("split_right", "ctrl+l")
set("previous_tab", "y")
set("next_tab", "o")
-- Rename the open tab; unbound by default. With a modifier it works in every mode.
-- set("rename_tab", "alt+r")

-- CHAT
set("chat_down", "j")
set("chat_up", "k")
set("chat_half_down", "d")
set("chat_half_up", "u")
set("chat_top", "g g")
set("chat_bottom", "shift+g")
set("chat_search", "/")
set("chat_search_backward", "?")
set("chat_next_match", "n")
set("chat_previous_match", "shift+n")
set("copy_message", "ctrl+c")

-- PROMPT
set("prompt_send", "enter")

-- Command palette lists and path pickers
set("list_down", "ctrl+j")
set("list_up", "ctrl+k")
set("open_split_right", "ctrl+enter")
set("open_split_down", "ctrl+shift+enter")
set("open_new_workspace", "alt+enter")
