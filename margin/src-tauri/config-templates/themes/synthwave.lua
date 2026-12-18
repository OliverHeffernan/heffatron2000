-- Synthwave
-- Neon pink and cyan on deep purple, straight off an 80s album cover: glowing
-- focus rings, neon island outlines, Futura in the interface and a Monaco
-- terminal. Shows off focus_glow, coloured island borders and fonts.
heffatron.scheme = "dark"

heffatron.colors.bg = "#1a1033"
heffatron.colors.panel = "#241447"
heffatron.colors.code = "#140b29"
heffatron.colors.hover = "#2f1b5c"
heffatron.colors.fg = "#f6e8ff"
heffatron.colors.muted = "#b49ad6"
heffatron.colors.faint = "#8a72b3"
heffatron.colors.border = "#3d2570"
heffatron.colors.accent = "#ff3cac"
heffatron.colors.green = "#3dffb5"
heffatron.colors.red = "#ff4d6d"
heffatron.colors.warning = "#ffd23f"
heffatron.colors.focus = "#00f0ff"
heffatron.colors["input-focus"] = "#ff3cac"
heffatron.colors["syntax-keyword"] = "#ff3cac"
heffatron.colors["syntax-string"] = "#ffd23f"
heffatron.colors["syntax-number"] = "#ff8a3d"
heffatron.colors["syntax-function"] = "#00f0ff"
heffatron.colors["syntax-comment"] = "#8a72b3"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#0d0620"
heffatron.colors.selection = "#4a2a8a"
heffatron.colors["island-border"] = "#ff3cac"
heffatron.colors["island-header"] = "#2a1652"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#140b29"
heffatron.terminal.foreground = "#f6e8ff"
heffatron.terminal.cursor = "#00f0ff"
heffatron.terminal.selectionBackground = "#4a2a8a"
heffatron.terminal.black = "#241447"
heffatron.terminal.red = "#ff4d6d"
heffatron.terminal.green = "#3dffb5"
heffatron.terminal.yellow = "#ffd23f"
heffatron.terminal.blue = "#4d9fff"
heffatron.terminal.magenta = "#ff3cac"
heffatron.terminal.cyan = "#00f0ff"
heffatron.terminal.white = "#d9c8f0"
heffatron.terminal.brightBlack = "#7a62a3"
heffatron.terminal.brightRed = "#ff7a93"
heffatron.terminal.brightGreen = "#7dffcf"
heffatron.terminal.brightYellow = "#ffe27a"
heffatron.terminal.brightBlue = "#85bcff"
heffatron.terminal.brightMagenta = "#ff7cc8"
heffatron.terminal.brightCyan = "#6ff7ff"
heffatron.terminal.brightWhite = "#ffffff"

-- Shape, type and motion
heffatron.fonts = { ui = "Futura", mono = "Menlo", terminal = "Monaco" }
heffatron.corner_scale = 1.5
heffatron.island_gap = 14
heffatron.island_border = 2
heffatron.shadows = true
heffatron.focus_glow = true
heffatron.tab_style = "pill"
heffatron.motion_scale = 1.3
heffatron.terminal_options = { cursor = "bar", cursor_blink = true, line_height = 1.15, padding = 12 }
