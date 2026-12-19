-- Crayon
-- A school art project: Comic Sans on construction-paper yellow over a sky-blue
-- canvas, chunky ink outlines, big round corners and extra-bouncy motion.
-- Shows off a playful interface font, a coloured canvas and motion_scale.
heffatron.scheme = "light"

heffatron.colors.bg = "#fffbea"
heffatron.colors.panel = "#fff3c4"
heffatron.colors.code = "#fff6d6"
heffatron.colors.hover = "#ffe58f"
heffatron.colors.fg = "#2d2a6e"
heffatron.colors.muted = "#55509a"
heffatron.colors.faint = "#7f7bb5"
heffatron.colors.border = "#f2d16b"
heffatron.colors.accent = "#d9541e"
heffatron.colors.green = "#2e8a3e"
heffatron.colors.red = "#d62839"
heffatron.colors.warning = "#a86a00"
heffatron.colors.focus = "#3a86ff"
heffatron.colors["input-focus"] = "#ff6b35"
heffatron.colors["syntax-keyword"] = "#d62839"
heffatron.colors["syntax-string"] = "#2e8a3e"
heffatron.colors["syntax-number"] = "#a86a00"
heffatron.colors["syntax-function"] = "#2f6fd6"
heffatron.colors["syntax-comment"] = "#7f7bb5"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#8ecae6"
heffatron.colors.selection = "#ffd6a5"
heffatron.colors["island-border"] = "#2d2a6e"
heffatron.colors["island-header"] = "#fff3c4"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#fffbea"
heffatron.terminal.foreground = "#2d2a6e"
heffatron.terminal.cursor = "#ff6b35"
heffatron.terminal.selectionBackground = "#ffd6a5"
heffatron.terminal.black = "#2d2a6e"
heffatron.terminal.red = "#d62839"
heffatron.terminal.green = "#2e8a3e"
heffatron.terminal.yellow = "#a86a00"
heffatron.terminal.blue = "#2f6fd6"
heffatron.terminal.magenta = "#b5179e"
heffatron.terminal.cyan = "#0f8fa5"
heffatron.terminal.white = "#c9c4a8"
heffatron.terminal.brightBlack = "#55509a"
heffatron.terminal.brightRed = "#ff5c6c"
heffatron.terminal.brightGreen = "#4cc260"
heffatron.terminal.brightYellow = "#e69b00"
heffatron.terminal.brightBlue = "#5c9dff"
heffatron.terminal.brightMagenta = "#d63cbf"
heffatron.terminal.brightCyan = "#2bbfd4"
heffatron.terminal.brightWhite = "#fffbea"

-- Shape, type and motion
heffatron.fonts = { ui = "Comic Sans MS", mono = "Menlo", terminal = "Menlo" }
heffatron.font_scale = 1.15
heffatron.corner_scale = 2.2
heffatron.island_gap = 16
heffatron.island_border = 3
heffatron.shadows = true
heffatron.focus_glow = true
heffatron.tab_bar_height = 44
heffatron.motion_scale = 2
heffatron.density = 1.1
heffatron.terminal_options = { cursor = "block", cursor_blink = true, line_height = 1.15, padding = 12, font_weight = "bold" }
