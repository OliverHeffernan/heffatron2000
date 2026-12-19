-- Bubblegum
-- Pastel pink and very round: the roundest corners, wide gaps, thick soft
-- outlines, roomy padding and bouncy, slower motion. Shows off corner_scale at
-- its maximum, density, island_border and motion_scale.
heffatron.scheme = "light"

heffatron.colors.bg = "#fff7fb"
heffatron.colors.panel = "#ffeef6"
heffatron.colors.code = "#fbeaf3"
heffatron.colors.hover = "#ffe0ef"
heffatron.colors.fg = "#4a2c40"
heffatron.colors.muted = "#8d6a81"
heffatron.colors.faint = "#a8879b"
heffatron.colors.border = "#f7d6e8"
heffatron.colors.accent = "#e0418a"
heffatron.colors.green = "#2f9e86"
heffatron.colors.red = "#d63a60"
heffatron.colors.warning = "#b07a0e"
heffatron.colors.focus = "#ff5fa2"
heffatron.colors["input-focus"] = "#ff9cc8"
heffatron.colors["syntax-keyword"] = "#a83fcf"
heffatron.colors["syntax-string"] = "#2f9e86"
heffatron.colors["syntax-number"] = "#d0661f"
heffatron.colors["syntax-function"] = "#3f7fe0"
heffatron.colors["syntax-comment"] = "#a8879b"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#ffe3f1"
heffatron.colors.selection = "#ffd1e8"
heffatron.colors["row-hover"] = "#ffe8f3"
heffatron.colors["island-border"] = "#f6c6df"
heffatron.colors["island-header"] = "#ffeaf4"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#fff7fb"
heffatron.terminal.foreground = "#4a2c40"
heffatron.terminal.cursor = "#ff5fa2"
heffatron.terminal.selectionBackground = "#ffd1e8"
heffatron.terminal.black = "#4a2c40"
heffatron.terminal.red = "#d63a60"
heffatron.terminal.green = "#2f9e86"
heffatron.terminal.yellow = "#b07a0e"
heffatron.terminal.blue = "#3f7fe0"
heffatron.terminal.magenta = "#a83fcf"
heffatron.terminal.cyan = "#1f9fb0"
heffatron.terminal.white = "#d9c3d0"
heffatron.terminal.brightBlack = "#8d6a81"
heffatron.terminal.brightRed = "#ff6f91"
heffatron.terminal.brightGreen = "#45c2a0"
heffatron.terminal.brightYellow = "#e6a52a"
heffatron.terminal.brightBlue = "#6b9bf0"
heffatron.terminal.brightMagenta = "#cc72ea"
heffatron.terminal.brightCyan = "#3cc0d0"
heffatron.terminal.brightWhite = "#fff7fb"

-- Shape, type and motion
heffatron.fonts = { ui = "Avenir Next", mono = "Menlo", terminal = "Menlo" }
heffatron.font_scale = 1.15
heffatron.corner_scale = 3
heffatron.island_gap = 18
heffatron.island_border = 2
heffatron.density = 1.25
heffatron.shadows = true
heffatron.focus_glow = true
heffatron.tab_bar_height = 44
heffatron.tab_style = "pill"
heffatron.motion_scale = 1.6
heffatron.chat_paragraph_spacing = 16
heffatron.terminal_options = { cursor = "bar", cursor_blink = true, line_height = 1.2, padding = 14 }
