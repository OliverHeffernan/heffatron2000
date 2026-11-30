export const colorLabels = {
  bg: "Background",
  panel: "Panels",
  code: "Code background",
  hover: "Hover",
  fg: "Text",
  muted: "Secondary text",
  faint: "Quiet text",
  border: "Borders",
  accent: "Accent",
  green: "Additions / success",
  red: "Deletions / errors",
  warning: "Warnings",
  focus: "Links / focus",
  "input-focus": "Input focus",
  "syntax-keyword": "Keywords",
  "syntax-string": "Strings",
  "syntax-number": "Numbers",
  "syntax-function": "Functions",
  "syntax-comment": "Comments",
};
export const terminalLabels = {
  background: "Background",
  foreground: "Text",
  cursor: "Cursor",
  selectionBackground: "Selection",
  black: "Black",
  red: "Red",
  green: "Green",
  yellow: "Yellow",
  blue: "Blue",
  magenta: "Magenta",
  cyan: "Cyan",
  white: "White",
  brightBlack: "Bright black",
  brightRed: "Bright red",
  brightGreen: "Bright green",
  brightYellow: "Bright yellow",
  brightBlue: "Bright blue",
  brightMagenta: "Bright magenta",
  brightCyan: "Bright cyan",
  brightWhite: "Bright white",
};
export interface Theme {
  id: string;
  name: string;
  scheme: "dark" | "light";
  colors: Record<keyof typeof colorLabels, string>;
  terminal: Record<keyof typeof terminalLabels, string>;
}
const dark: Theme = {
  id: "dark",
  name: "heffatron2000 Dark",
  scheme: "dark",
  colors: {
    bg: "#171817",
    panel: "#1c1d1b",
    code: "#141513",
    hover: "#272925",
    fg: "#e9e7df",
    muted: "#a1a398",
    faint: "#767a70",
    border: "#33362e",
    accent: "#c3d0ad",
    green: "#a6c6a4",
    red: "#e3aba0",
    warning: "#d9bd87",
    focus: "#b1c5dc",
    "input-focus": "#697365",
    "syntax-keyword": "#c7b5e6",
    "syntax-string": "#aacb9b",
    "syntax-number": "#dfc18b",
    "syntax-function": "#9ec5dd",
    "syntax-comment": "#92998c",
  },
  terminal: {
    background: "#171817",
    foreground: "#e9e7df",
    cursor: "#c3d0ad",
    selectionBackground: "#3a4438",
    black: "#2e3436",
    red: "#cc0000",
    green: "#4e9a06",
    yellow: "#c4a000",
    blue: "#3465a4",
    magenta: "#75507b",
    cyan: "#06989a",
    white: "#d3d7cf",
    brightBlack: "#555753",
    brightRed: "#ef2929",
    brightGreen: "#8ae234",
    brightYellow: "#fce94f",
    brightBlue: "#729fcf",
    brightMagenta: "#ad7fa8",
    brightCyan: "#34e2e2",
    brightWhite: "#eeeeec",
  },
};
const light: Theme = {
  id: "light",
  name: "heffatron2000 Light",
  scheme: "light",
  colors: {
    bg: "#faf9f5",
    panel: "#f2f1eb",
    code: "#f5f4ef",
    hover: "#e8e8df",
    fg: "#292c26",
    muted: "#62685b",
    faint: "#777c70",
    border: "#dedfd5",
    accent: "#4c653c",
    green: "#356846",
    red: "#9c3e31",
    warning: "#8b641e",
    focus: "#426791",
    "input-focus": "#91a08a",
    "syntax-keyword": "#77549c",
    "syntax-string": "#3e6d39",
    "syntax-number": "#855818",
    "syntax-function": "#346883",
    "syntax-comment": "#707568",
  },
  terminal: {
    ...dark.terminal,
    background: "#faf9f5",
    foreground: "#292c26",
    cursor: "#4c653c",
    selectionBackground: "#d3ddc9",
  },
};
export const builtInThemes: Theme[] = [dark, light];

/** What init.lua set; see src-tauri/src/config.rs. */
export interface Config {
  scheme: "dark" | "light";
  agent: string | null;
  model: string | null;
  executables: Record<string, string>;
  sidebar: "left" | "right";
  /** Multiplies every font size in the app. */
  fontScale: number;
  colors: Record<string, string>;
  terminal: Record<string, string>;
  keymap: Record<string, string>;
}
export interface LoadedConfig {
  dir: string;
  config: Config | null;
  error: string | null;
}

/** The built-in theme for the config's scheme, with the colours it set on top. */
export function themeFrom(config: Config | null): Theme {
  const base = config?.scheme === "light" ? light : dark;
  if (!config) return base;
  return {
    id: "config",
    name: "init.lua",
    scheme: base.scheme,
    colors: { ...base.colors, ...config.colors },
    terminal: { ...base.terminal, ...config.terminal },
  };
}
