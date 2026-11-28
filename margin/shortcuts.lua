-- heffatron2000 modal navigation shortcuts.
-- Edit this file in the app config directory; restart the app to reload it.
-- Modifiers: ctrl, shift, alt, meta. Keys are case-insensitive.
return {
  next_thread = "j",
  previous_thread = "k",
  enter = "enter",
  back = "escape",
  pane_left = "h",
  pane_down = "j",
  pane_up = "k",
  pane_right = "l",
  move_pane_left = "shift+h",
  move_pane_down = "shift+j",
  move_pane_up = "shift+k",
  move_pane_right = "shift+l",
  split_left = "ctrl+h",
  split_down = "ctrl+j",
  split_up = "ctrl+k",
  split_right = "ctrl+l",
  previous_tab = "y",
  next_tab = "o",
  chat_down = "j",
  chat_up = "k",
  prompt_send = "enter",
  -- Escape goes to the terminal (Neovim, shells), so leaving it uses this instead.
  terminal_back = "shift+escape",
}
