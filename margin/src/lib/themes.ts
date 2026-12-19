import type { Binding } from "./shortcuts";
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
/** Colours a theme may set; unset, the stylesheet derives them. See OPTIONAL_COLORS in config.rs. */
export const optionalColors = [
  "canvas",
  "selection",
  "row-hover",
  "control-border",
  "island-border",
  "island-header",
  // The link hints browser tabs draw over pages.
  "hint",
  "hint_fg",
  "hint_border",
] as const;
export type OptionalColor = (typeof optionalColors)[number];
export interface Theme {
  id: string;
  name: string;
  scheme: "dark" | "light";
  /** Optional colours: unset, the stylesheet derives them from the others. */
  colors: Record<keyof typeof colorLabels, string> & Partial<Record<OptionalColor, string>>;
  terminal: Record<keyof typeof terminalLabels, string>;
}
const dark: Theme = {
  id: "dark",
  name: "heffatron2000 Dark",
  scheme: "dark",
  colors: {
    bg: "#191a1c",
    panel: "#2b2d30",
    code: "#2b2d30",
    hover: "#393b40",
    fg: "#dfe1e5",
    muted: "#9da0a8",
    faint: "#6f737a",
    border: "#393b40",
    accent: "#3574f0",
    green: "#5fb865",
    red: "#f75464",
    warning: "#f2c55c",
    focus: "#548af7",
    "input-focus": "#3574f0",
    "syntax-keyword": "#cf8e6d",
    "syntax-string": "#6aab73",
    "syntax-number": "#2aacb8",
    "syntax-function": "#56a8f5",
    "syntax-comment": "#7a7e85",
  },
  terminal: {
    background: "#191a1c",
    foreground: "#dfe1e5",
    cursor: "#ced0d6",
    selectionBackground: "#214283",
    black: "#000000",
    red: "#f0524f",
    green: "#5c962c",
    yellow: "#a68a0d",
    blue: "#3993d4",
    magenta: "#a771bf",
    cyan: "#00a3a3",
    white: "#808080",
    brightBlack: "#595959",
    brightRed: "#ff4050",
    brightGreen: "#4fc414",
    brightYellow: "#e5bf00",
    brightBlue: "#1fb0ff",
    brightMagenta: "#ed7eed",
    brightCyan: "#00e5e5",
    brightWhite: "#ffffff",
  },
};
const light: Theme = {
  id: "light",
  name: "heffatron2000 Light",
  scheme: "light",
  colors: {
    bg: "#ffffff",
    panel: "#f7f8fa",
    code: "#f2f3f5",
    hover: "#dfe1e5",
    fg: "#1e1f22",
    muted: "#6c707e",
    faint: "#818594",
    border: "#ebecf0",
    accent: "#3574f0",
    green: "#208a3c",
    red: "#db3b4b",
    warning: "#a46704",
    focus: "#2f6bdc",
    "input-focus": "#3574f0",
    "syntax-keyword": "#0033b3",
    "syntax-string": "#067d17",
    "syntax-number": "#1750eb",
    "syntax-function": "#00627a",
    "syntax-comment": "#8c8c8c",
  },
  terminal: {
    ...dark.terminal,
    background: "#ffffff",
    foreground: "#1e1f22",
    cursor: "#1e1f22",
    selectionBackground: "#a6d2ff",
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
  /** Every key binding, the built-in ones included. */
  keymap: Binding[];
  /** False skips PANES mode between WORKSPACES and the widgets. */
  panesMode: boolean;
  /** Milliseconds to wait for the next key of a chord; null waits for ever. */
  chordTimeout: number | null;
  /** Heff's own agent and model; unset values use agent and model. */
  heff?: { agent: string | null; model: string | null };
  /** Installed font families put in front of the bundled fonts, by role. */
  fonts?: { ui: string | null; mono: string | null; terminal: string | null };
  /** The screen corner notifications stack in. */
  notifications?: NotificationCorner;
  /** How file edits in the chat show their diff. */
  diff?: "inline" | "side-by-side";
  /** The chat column fills its pane instead of stopping at 820px. */
  chatFullWidth?: boolean;
  /** Multiplies every rounded corner; 0 squares them. */
  cornerScale?: number;
  /** Pixels between islands, and between an island and the window's edge. */
  islandGap?: number;
  /** Islands and raised controls cast shadows. */
  shadows?: boolean;
  /** The chat column's widest in pixels; narrower panes shrink it. */
  chatWidth?: number;
  chatLineHeight?: number;
  /** Pixels between paragraphs, lists and code blocks in chat. */
  chatParagraphSpacing?: number;
  tabBarHeight?: number;
  tabStyle?: "pill" | "underline";
  tabIcons?: boolean;
  /** Island border width in pixels; 0 hides it. */
  islandBorder?: number;
  focusGlow?: boolean;
  /** Multiplies every animation's duration; 0 turns animation off. */
  motionScale?: number;
  /** Multiplies padding and spacing inside controls, cards and messages. */
  density?: number;
  statusBar?: boolean;
  toolStripe?: boolean;
  /** macOS: the canvas shows the desktop, blurred. */
  vibrancy?: boolean;
  /** OpenType feature tags for interface text, "-tag" turning one off; null uses the font's defaults. */
  fontFeatures?: string[] | null;
  terminalOptions?: TerminalOptions;
  /** macOS: where the window buttons sit. */
  titlebar?: "align" | "band" | "inside";
  /** With the "inside" layout, the sidebar button left of the first tab. */
  titlebarSidebarButton?: boolean;
  /** Tell the OS when a chat finishes, fails or needs the user while it is off screen. */
  systemNotifications?: boolean;
  /** Jobs from heffatron.schedule.add, by name, with how each is scheduled. */
  /** Every job in the config, with the devices it runs on, by name, or "all". */
  jobs?: { name: string; summary: string; on: string[] }[];
  /** Built-in palette commands heffatron.palette.remove hid, by ID. */
  paletteRemoved?: string[];
}
export interface TerminalOptions {
  cursor: "block" | "bar" | "underline";
  cursorBlink: boolean;
  /** Row height as a multiple of the font's. */
  lineHeight: number;
  /** Pixels between the text and the terminal's edge. */
  padding: number;
  /** "normal", "bold" or "100" to "900". */
  fontWeight: string;
  /** Pixels; null follows the chat's text size. */
  fontSize: number | null;
}
export type NotificationCorner = "bottom-right" | "bottom-left" | "top-right" | "top-left";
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
