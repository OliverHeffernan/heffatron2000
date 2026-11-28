# Modal navigation shortcuts

The desktop app creates `shortcuts.lua` in its Tauri application config directory the first time it starts. On macOS this is `~/Library/Application Support/dev.heffatron2000.desktop/shortcuts.lua`; on Windows it is `%APPDATA%/dev.heffatron2000.desktop/shortcuts.lua`; on Linux it is `~/.config/dev.heffatron2000.desktop/shortcuts.lua`. Edit that file and restart the app to reload bindings. The template is [`shortcuts.lua`](./shortcuts.lua).

The file must return a Lua table of string bindings. Supported modifiers are `ctrl`, `shift`, `alt`, and `meta` (`cmd` is accepted as an alias). Supported keys include letters, digits, `space`, `enter`, `escape`, `tab`, and arrow names. Omitted bindings use their defaults. The app reads the table as data and does not execute Lua code.

The default mode entry is `ctrl+space`. It enters THREADS; Enter descends through PANES, the active widget mode, and PROMPT for chat. Escape ascends the same path and exits navigation from THREADS. In PANES, `h/j/k/l` moves focus, Shift plus those keys moves the active tab to an adjacent pane, Ctrl plus those keys splits the focused pane, and `y/o` changes tabs. In CHAT, `j/k` scrolls and Enter focuses the composer. In PROMPT, Enter sends and Escape returns to CHAT.

All action names and default values are in `shortcuts.lua`. Avoid assigning the same key to multiple actions in one mode because the first matching action takes precedence.
