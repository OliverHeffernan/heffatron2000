-- Hacker
-- Phosphor green on pure black, as if the whole app were a 1983 terminal:
-- Monaco everywhere, square corners, thin green outlines, a blinking block
-- cursor and full-width chats. Shows off a monospace interface and a
-- one-colour palette.
heffatron.scheme = "dark"

heffatron.colors.bg = "#000000"
heffatron.colors.panel = "#031003"
heffatron.colors.code = "#041604"
heffatron.colors.hover = "#0a2a0a"
heffatron.colors.fg = "#33ff66"
heffatron.colors.muted = "#22b84a"
heffatron.colors.faint = "#189038"
heffatron.colors.border = "#0f4d1f"
heffatron.colors.accent = "#66ff99"
heffatron.colors.green = "#33ff66"
heffatron.colors.red = "#ff3333"
heffatron.colors.warning = "#ffcc00"
heffatron.colors.focus = "#66ff99"
heffatron.colors["input-focus"] = "#1fae45"
heffatron.colors["syntax-keyword"] = "#7dffa0"
heffatron.colors["syntax-string"] = "#c6ff6b"
heffatron.colors["syntax-number"] = "#ffcc00"
heffatron.colors["syntax-function"] = "#33ff66"
heffatron.colors["syntax-comment"] = "#189038"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#000000"
heffatron.colors.selection = "#0f4d1f"
heffatron.colors["island-border"] = "#1fae45"
heffatron.colors["island-header"] = "#041604"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#000000"
heffatron.terminal.foreground = "#33ff66"
heffatron.terminal.cursor = "#33ff66"
heffatron.terminal.selectionBackground = "#0f4d1f"
heffatron.terminal.black = "#000000"
heffatron.terminal.red = "#ff3333"
heffatron.terminal.green = "#33ff66"
heffatron.terminal.yellow = "#ffcc00"
heffatron.terminal.blue = "#33ccff"
heffatron.terminal.magenta = "#ff66ff"
heffatron.terminal.cyan = "#33ffcc"
heffatron.terminal.white = "#b3ffc6"
heffatron.terminal.brightBlack = "#189038"
heffatron.terminal.brightRed = "#ff6666"
heffatron.terminal.brightGreen = "#66ff99"
heffatron.terminal.brightYellow = "#ffe066"
heffatron.terminal.brightBlue = "#66d9ff"
heffatron.terminal.brightMagenta = "#ff99ff"
heffatron.terminal.brightCyan = "#66ffdd"
heffatron.terminal.brightWhite = "#e6ffec"

-- Shape, type and motion
heffatron.fonts = { ui = "Monaco", mono = "Monaco", terminal = "Monaco" }
heffatron.font_scale = 1
heffatron.corner_scale = 0
heffatron.island_gap = 6
heffatron.island_border = 1
heffatron.shadows = false
heffatron.focus_glow = true
heffatron.tab_bar_height = 32
heffatron.tab_style = "underline"
heffatron.tab_icons = false
heffatron.chat_full_width = true
heffatron.chat_line_height = 1.35
heffatron.motion_scale = 0.3
heffatron.terminal_options = { cursor = "block", cursor_blink = true, line_height = 1, padding = 8 }
