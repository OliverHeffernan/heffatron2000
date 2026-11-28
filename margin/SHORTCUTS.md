# Modal navigation shortcuts

The desktop app creates `shortcuts.lua` in its Tauri application config directory the first time it starts. On macOS this is `~/Library/Application Support/dev.heffatron2000.desktop/shortcuts.lua`; on Windows it is `%APPDATA%/dev.heffatron2000.desktop/shortcuts.lua`; on Linux it is `~/.config/dev.heffatron2000.desktop/shortcuts.lua`. Edit that file and restart the app to reload bindings. The template is [`shortcuts.lua`](./shortcuts.lua).

The file must return a Lua table of string bindings. Supported modifiers are `ctrl`, `shift`, `alt`, and `meta` (`cmd` is accepted as an alias). Supported keys include letters, digits, `space`, `enter`, `escape`, `tab`, and arrow names. Omitted bindings use their defaults. The app reads the table as data and does not execute Lua code.

Modes nest THREADS > PANES > widget (CHAT, TERMINAL, BRIEF, ...) > PROMPT. Enter moves down a level and Escape moves up; there is no separate shortcut to turn navigation on. The mode follows focus, so clicking into the chat box puts you in PROMPT and clicking a thread puts you in THREADS. Enter on a button, link or field keeps its normal meaning. Escape is passed through to the terminal (for Neovim and shells), so leaving TERMINAL uses `terminal_back` (default `shift+escape`). In THREADS, `j/k` changes thread. In PANES, `h/j/k/l` moves focus, Shift plus those keys moves the active tab to an adjacent pane, Ctrl plus those keys splits the focused pane, and `y/o` changes tabs. In CHAT, `j/k` scrolls. In PROMPT, Enter sends.

All action names and default values are in `shortcuts.lua`. Avoid assigning the same key to multiple actions in one mode because the first matching action takes precedence.
