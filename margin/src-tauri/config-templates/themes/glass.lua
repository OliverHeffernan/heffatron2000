-- Glass
-- A cool slate dark theme for macOS: the window behind the panes is blurred and
-- translucent, with soft rounded islands, outlines and shadows. Shows off vibrancy,
-- the optional canvas and island colours, corner_scale and focus_glow.
heffatron.scheme = "dark"

heffatron.colors.bg = "#1c1f26"
heffatron.colors.panel = "#232731"
heffatron.colors.code = "#171a20"
heffatron.colors.hover = "#2c313c"
heffatron.colors.fg = "#e6e9ef"
heffatron.colors.muted = "#9aa3b2"
heffatron.colors.faint = "#69717f"
heffatron.colors.border = "#323844"
heffatron.colors.accent = "#8ab4f8"
heffatron.colors.green = "#81c995"
heffatron.colors.red = "#f28b82"
heffatron.colors.warning = "#fdd663"
heffatron.colors.focus = "#8ab4f8"
heffatron.colors["input-focus"] = "#5b7fc0"
heffatron.colors["syntax-keyword"] = "#c58af9"
heffatron.colors["syntax-string"] = "#81c995"
heffatron.colors["syntax-number"] = "#fcad70"
heffatron.colors["syntax-function"] = "#8ab4f8"
heffatron.colors["syntax-comment"] = "#6f7786"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#0f1115"
heffatron.colors.selection = "#34405a"
heffatron.colors["island-border"] = "#3a4150"
heffatron.colors["island-header"] = "#20242c"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#171a20"
heffatron.terminal.foreground = "#e6e9ef"
heffatron.terminal.cursor = "#8ab4f8"
heffatron.terminal.selectionBackground = "#34405a"
heffatron.terminal.black = "#2a2e36"
heffatron.terminal.red = "#f28b82"
heffatron.terminal.green = "#81c995"
heffatron.terminal.yellow = "#fdd663"
heffatron.terminal.blue = "#8ab4f8"
heffatron.terminal.magenta = "#c58af9"
heffatron.terminal.cyan = "#78d9ec"
heffatron.terminal.white = "#c4c9d2"
heffatron.terminal.brightBlack = "#646c7a"
heffatron.terminal.brightRed = "#f6aea9"
heffatron.terminal.brightGreen = "#a8dab5"
heffatron.terminal.brightYellow = "#fde293"
heffatron.terminal.brightBlue = "#aecbfa"
heffatron.terminal.brightMagenta = "#d7aefb"
heffatron.terminal.brightCyan = "#a1e4f2"
heffatron.terminal.brightWhite = "#f8f9fb"

-- Shape, type and motion
heffatron.vibrancy = true
heffatron.fonts = { ui = "Helvetica Neue", mono = "Menlo", terminal = "Menlo" }
heffatron.corner_scale = 1.4
heffatron.island_gap = 12
heffatron.island_border = 1
heffatron.shadows = true
heffatron.focus_glow = true
heffatron.terminal_options = { cursor = "bar", cursor_blink = true, line_height = 1.1, padding = 10 }
