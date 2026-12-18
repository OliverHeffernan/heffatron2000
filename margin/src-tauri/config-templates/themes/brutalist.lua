-- Brutalist
-- Black on white on safety yellow: square corners, the thickest borders,
-- no shadows, no glow, no animation and Courier New everywhere, the interface
-- included. Shows off corner_scale 0, island_border 4, motion_scale 0, the
-- optional colours and a bold terminal font.
heffatron.scheme = "light"

heffatron.colors.bg = "#ffffff"
heffatron.colors.panel = "#f2f2f2"
heffatron.colors.code = "#ececec"
heffatron.colors.hover = "#ffe500"
heffatron.colors.fg = "#000000"
heffatron.colors.muted = "#333333"
heffatron.colors.faint = "#5c5c5c"
heffatron.colors.border = "#000000"
heffatron.colors.accent = "#d42a00"
heffatron.colors.green = "#007a2f"
heffatron.colors.red = "#d10000"
heffatron.colors.warning = "#8f5600"
heffatron.colors.focus = "#000000"
heffatron.colors["input-focus"] = "#d42a00"
heffatron.colors["syntax-keyword"] = "#0000ee"
heffatron.colors["syntax-string"] = "#007a2f"
heffatron.colors["syntax-number"] = "#d10000"
heffatron.colors["syntax-function"] = "#000000"
heffatron.colors["syntax-comment"] = "#5c5c5c"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#ffe500"
heffatron.colors.selection = "#ffe500"
heffatron.colors["row-hover"] = "#ffe500"
heffatron.colors["control-border"] = "#000000"
heffatron.colors["island-border"] = "#000000"
heffatron.colors["island-header"] = "#ffffff"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#ffffff"
heffatron.terminal.foreground = "#000000"
heffatron.terminal.cursor = "#000000"
heffatron.terminal.selectionBackground = "#ffe500"
heffatron.terminal.black = "#000000"
heffatron.terminal.red = "#d10000"
heffatron.terminal.green = "#007a2f"
heffatron.terminal.yellow = "#8f5600"
heffatron.terminal.blue = "#0000ee"
heffatron.terminal.magenta = "#b000b0"
heffatron.terminal.cyan = "#007a8a"
heffatron.terminal.white = "#bdbdbd"
heffatron.terminal.brightBlack = "#555555"
heffatron.terminal.brightRed = "#ff2a2a"
heffatron.terminal.brightGreen = "#00a040"
heffatron.terminal.brightYellow = "#c07800"
heffatron.terminal.brightBlue = "#3a3aff"
heffatron.terminal.brightMagenta = "#e000e0"
heffatron.terminal.brightCyan = "#00a0b0"
heffatron.terminal.brightWhite = "#ffffff"

-- Shape, type and motion
heffatron.fonts = { ui = "Courier New", mono = "Courier New", terminal = "Courier New" }
heffatron.font_scale = 1.15
heffatron.corner_scale = 0
heffatron.island_gap = 14
heffatron.island_border = 4
heffatron.shadows = false
heffatron.focus_glow = false
heffatron.tab_bar_height = 48
heffatron.tab_style = "underline"
heffatron.tab_icons = false
heffatron.motion_scale = 0
heffatron.terminal_options = { cursor = "block", cursor_blink = false, line_height = 1.1, padding = 12, font_weight = "bold" }
