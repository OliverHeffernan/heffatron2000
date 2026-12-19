-- Compact
-- A dense IDE theme on graphite: small type, tight padding, thin tabs and
-- full-width chats so more fits on screen. Shows off density, font_scale,
-- tab_bar_height, chat_full_width, font_features on the bundled Inter (tabular
-- and slashed-zero digits) and a small terminal font.
heffatron.scheme = "dark"

heffatron.colors.bg = "#1b1d21"
heffatron.colors.panel = "#212329"
heffatron.colors.code = "#16181b"
heffatron.colors.hover = "#2a2d34"
heffatron.colors.fg = "#d7dae0"
heffatron.colors.muted = "#8b919c"
heffatron.colors.faint = "#5f6570"
heffatron.colors.border = "#2c2f36"
heffatron.colors.accent = "#4c9aff"
heffatron.colors.green = "#5fb36b"
heffatron.colors.red = "#e5534b"
heffatron.colors.warning = "#d29922"
heffatron.colors.focus = "#4c9aff"
heffatron.colors["input-focus"] = "#3b6fb6"
heffatron.colors["syntax-keyword"] = "#c678dd"
heffatron.colors["syntax-string"] = "#98c379"
heffatron.colors["syntax-number"] = "#d19a66"
heffatron.colors["syntax-function"] = "#61afef"
heffatron.colors["syntax-comment"] = "#6a717d"

-- Optional colours; any left unset are derived from the ones above
heffatron.colors.canvas = "#141518"

-- Terminal palette (xterm.js)
heffatron.terminal.background = "#16181b"
heffatron.terminal.foreground = "#d7dae0"
heffatron.terminal.cursor = "#4c9aff"
heffatron.terminal.selectionBackground = "#2f3b52"
heffatron.terminal.black = "#282c34"
heffatron.terminal.red = "#e06c75"
heffatron.terminal.green = "#98c379"
heffatron.terminal.yellow = "#e5c07b"
heffatron.terminal.blue = "#61afef"
heffatron.terminal.magenta = "#c678dd"
heffatron.terminal.cyan = "#56b6c2"
heffatron.terminal.white = "#abb2bf"
heffatron.terminal.brightBlack = "#5c6370"
heffatron.terminal.brightRed = "#ef7d86"
heffatron.terminal.brightGreen = "#a9d18e"
heffatron.terminal.brightYellow = "#f0d197"
heffatron.terminal.brightBlue = "#7ec0f7"
heffatron.terminal.brightMagenta = "#d79ae8"
heffatron.terminal.brightCyan = "#6fcbd6"
heffatron.terminal.brightWhite = "#e6e9ef"

-- Shape, type and motion
heffatron.font_scale = 0.95
heffatron.font_features = { "tnum", "zero" }
heffatron.density = 0.7
heffatron.corner_scale = 0.4
heffatron.island_gap = 4
heffatron.island_border = 1
heffatron.shadows = false
heffatron.tab_bar_height = 32
heffatron.tab_style = "pill"
heffatron.tab_icons = true
heffatron.chat_full_width = true
heffatron.chat_line_height = 1.35
heffatron.chat_paragraph_spacing = 8
heffatron.motion_scale = 0.5
heffatron.status_bar = true
heffatron.tool_stripe = true
heffatron.terminal_options = { cursor = "bar", cursor_blink = false, line_height = 1, padding = 4, font_size = 12 }
