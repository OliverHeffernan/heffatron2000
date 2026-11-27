export const colorLabels = {
  bg: "Background", panel: "Panels", code: "Code background", hover: "Hover",
  fg: "Text", muted: "Secondary text", faint: "Quiet text", border: "Borders",
  accent: "Accent", green: "Additions / success", red: "Deletions / errors", warning: "Warnings",
  focus: "Links / focus", "input-focus": "Input focus",
  "syntax-keyword": "Keywords", "syntax-string": "Strings", "syntax-number": "Numbers",
  "syntax-function": "Functions", "syntax-comment": "Comments",
};
export const terminalLabels = {
  background: "Background", foreground: "Text", cursor: "Cursor", selectionBackground: "Selection",
  black: "Black", red: "Red", green: "Green", yellow: "Yellow", blue: "Blue", magenta: "Magenta", cyan: "Cyan", white: "White",
  brightBlack: "Bright black", brightRed: "Bright red", brightGreen: "Bright green", brightYellow: "Bright yellow",
  brightBlue: "Bright blue", brightMagenta: "Bright magenta", brightCyan: "Bright cyan", brightWhite: "Bright white",
};
export interface Theme {
  id: string;
  name: string;
  scheme: "dark" | "light";
  colors: Record<keyof typeof colorLabels, string>;
  terminal: Record<keyof typeof terminalLabels, string>;
}
const dark: Theme = {
  id: "dark", name: "heffatron2000 Dark", scheme: "dark",
  colors: {
    bg: "#171817", panel: "#1c1d1b", code: "#141513", hover: "#272925", fg: "#e9e7df", muted: "#a1a398",
    faint: "#767a70", border: "#33362e", accent: "#c3d0ad", green: "#a6c6a4", red: "#e3aba0", warning: "#d9bd87",
    focus: "#b1c5dc", "input-focus": "#697365", "syntax-keyword": "#c7b5e6", "syntax-string": "#aacb9b",
    "syntax-number": "#dfc18b", "syntax-function": "#9ec5dd", "syntax-comment": "#92998c",
  },
  terminal: {
    background: "#171817", foreground: "#e9e7df", cursor: "#c3d0ad", selectionBackground: "#3a4438",
    black: "#2e3436", red: "#cc0000", green: "#4e9a06", yellow: "#c4a000", blue: "#3465a4", magenta: "#75507b", cyan: "#06989a", white: "#d3d7cf",
    brightBlack: "#555753", brightRed: "#ef2929", brightGreen: "#8ae234", brightYellow: "#fce94f",
    brightBlue: "#729fcf", brightMagenta: "#ad7fa8", brightCyan: "#34e2e2", brightWhite: "#eeeeec",
  },
};
const light: Theme = {
  id: "light", name: "heffatron2000 Light", scheme: "light",
  colors: {
    bg: "#faf9f5", panel: "#f2f1eb", code: "#f5f4ef", hover: "#e8e8df", fg: "#292c26", muted: "#62685b",
    faint: "#777c70", border: "#dedfd5", accent: "#4c653c", green: "#356846", red: "#9c3e31", warning: "#8b641e",
    focus: "#426791", "input-focus": "#91a08a", "syntax-keyword": "#77549c", "syntax-string": "#3e6d39",
    "syntax-number": "#855818", "syntax-function": "#346883", "syntax-comment": "#707568",
  },
  terminal: { ...dark.terminal, background: "#faf9f5", foreground: "#292c26", cursor: "#4c653c", selectionBackground: "#d3ddc9" },
};
// iceColdTheme leaves Normal transparent and defines no ANSI palette. Surfaces
// adapt its CursorLine/NormalFloat colours; ANSI defaults remain Margin's.
const iceCold: Theme = {
  id: "ice-cold", name: "iceColdTheme", scheme: "dark",
  colors: {
    bg: "#07080d", panel: "#16202d", code: "#07080d", hover: "#16202d", fg: "#ffffff", muted: "#7b9fcb",
    faint: "#606060", border: "#283d55", accent: "#77f1fc", green: "#42ffad", red: "#ff5370", warning: "#fce094",
    focus: "#93d8fc", "input-focus": "#4371aa", "syntax-keyword": "#77f1fc", "syntax-string": "#fc996f",
    "syntax-number": "#e0e2ea", "syntax-function": "#42ffad", "syntax-comment": "#606060",
  },
  terminal: { ...dark.terminal, background: "#07080d", foreground: "#ffffff", cursor: "#ffffff", selectionBackground: "#4f5258" },
};
export const builtInThemes: Theme[] = [dark, light, iceCold];
export interface ThemePreferences { selected: string; custom: Theme[] }
export const themeStorageKey = "margin.themes";
export const isColor = (value: unknown): value is string => typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value);
export function validCustomTheme(value: unknown): value is Theme {
  if (!value || typeof value !== "object") return false;
  const theme = value as Theme;
  return typeof theme.id === "string" && /^custom-[\w-]+$/.test(theme.id)
    && typeof theme.name === "string" && !!theme.name.trim() && theme.name.trim().length <= 80
    && (theme.scheme === "dark" || theme.scheme === "light")
    && !!theme.colors && Object.keys(colorLabels).every(key => isColor(theme.colors[key as keyof Theme["colors"]]))
    && !!theme.terminal && Object.keys(terminalLabels).every(key => isColor(theme.terminal[key as keyof Theme["terminal"]]));
}
export function readThemePreferences(raw: string | null, legacy: string | null): ThemePreferences {
  const fallback = { selected: legacy === "light" ? "light" : "dark", custom: [] };
  try {
    const value: unknown = JSON.parse(raw ?? "null");
    if (!value || typeof value !== "object" || !("custom" in value) || !Array.isArray(value.custom)) return fallback;
    const ids = new Set<string>();
    const custom = value.custom.filter((theme): theme is Theme => {
      if (!validCustomTheme(theme) || ids.has(theme.id)) return false;
      ids.add(theme.id);
      return true;
    });
    const selected = "selected" in value && [...builtInThemes, ...custom].some(theme => theme.id === value.selected) ? String(value.selected) : fallback.selected;
    return { selected, custom };
  } catch { return fallback; }
}
export function saveCustomTheme(preferences: ThemePreferences, theme: Theme): ThemePreferences {
  if (!validCustomTheme(theme)) throw new Error("Give the theme a name and use six-digit hex colours, such as #82aaff.");
  const saved = { ...theme, name: theme.name.trim() };
  return { selected: saved.id, custom: [...preferences.custom.filter(item => item.id !== saved.id), saved] };
}
export function deleteCustomTheme(preferences: ThemePreferences, id: string): ThemePreferences {
  return { selected: preferences.selected === id ? "dark" : preferences.selected, custom: preferences.custom.filter(theme => theme.id !== id) };
}
