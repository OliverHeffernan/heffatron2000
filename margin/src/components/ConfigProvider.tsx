import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { desktop } from "../lib/api";
import { macTitlebar } from "./app/TitlebarSpacer";
import type { Keymap } from "../lib/shortcuts";
import { optionalColors, themeFrom, type Config, type LoadedConfig, type Theme } from "../lib/themes";

interface ConfigState {
  config: Config | null;
  theme: Theme;
  /** Every key binding; empty until the config loads, and in the browser demo. */
  keymap: Keymap;
  dir: string;
  error: string | null;
}
const ConfigContext = createContext<ConfigState | null>(null);

/** Runs the user's init.lua (in the backend) and follows its reloads. A failed run
 *  keeps the last working config and reports the error. */
export function ConfigProvider({ children }: { children: ReactNode }) {
  const [config, setConfig] = useState<Config | null>(null);
  const [dir, setDir] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!desktop) return;
    const apply = (loaded: LoadedConfig) => {
      setDir(loaded.dir);
      setError(loaded.error);
      if (loaded.config) setConfig(loaded.config);
    };
    let unlisten: (() => void) | undefined;
    let alive = true;
    void listen<LoadedConfig>("margin://config", (event) => apply(event.payload)).then((stop) => {
      if (alive) unlisten = stop;
      else stop();
    });
    void invoke<LoadedConfig>("load_config").then(apply, (failure) => setError(String(failure)));
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);
  const theme = useMemo(() => themeFrom(config), [config]);
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = theme.scheme;
    root.style.colorScheme = theme.scheme;
    for (const [key, value] of Object.entries(theme.colors))
      root.style.setProperty(`--${key}`, value);
    // Unset, these fall back to the stylesheet's values derived from the other colours.
    for (const key of optionalColors) if (!theme.colors[key]) root.style.removeProperty(`--${key}`);
    for (const [key, value] of Object.entries(theme.terminal))
      root.style.setProperty(`--terminal-${key}`, value);
  }, [theme]);
  useLayoutEffect(() => {
    // Without a config, such as in the browser demo, the stylesheet's default applies.
    if (!config) return;
    const root = document.documentElement.style;
    root.setProperty("--font-scale", String(config.fontScale));
    root.setProperty("--corner-scale", String(config.cornerScale ?? 1));
    root.setProperty("--island-gap", `${config.islandGap ?? 10}px`);
    root.setProperty("--island-border-width", `${config.islandBorder ?? 1}px`);
    root.setProperty("--tab-bar-height", `${config.tabBarHeight ?? 40}px`);
    root.setProperty("--motion-scale", String(config.motionScale ?? 1));
    root.setProperty("--density", String(config.density ?? 1));
    root.setProperty("--chat-line-height", String(config.chatLineHeight ?? 1.5));
    root.setProperty("--chat-paragraph-spacing", `${config.chatParagraphSpacing ?? 12}px`);
    root.setProperty("--terminal-padding", `${config.terminalOptions?.padding ?? 8}px`);
    // 100% rather than none, so the stylesheet can take min() of it.
    root.setProperty("--chat-width", config.chatFullWidth ? "100%" : `${config.chatWidth ?? 820}px`);
    // Tags are checked by the backend (four letters or digits, maybe after a "-").
    const features = config.fontFeatures;
    if (features) {
      const list = features.map((tag) => (tag.startsWith("-") ? `"${tag.slice(1)}" 0` : `"${tag}"`));
      root.setProperty("--ui-font-features", list.length ? list.join(", ") : "normal");
    } else root.removeProperty("--ui-font-features");
    const titlebar = macTitlebar ? (config.titlebar ?? "align") : "native";
    Object.assign(document.documentElement.dataset, {
      shadows: config.shadows === false ? "off" : "on",
      focusGlow: config.focusGlow === false ? "off" : "on",
      tabStyle: config.tabStyle ?? "pill",
      tabIcons: config.tabIcons === false ? "off" : "on",
      statusBar: config.statusBar === false ? "off" : "on",
      // The "inside" layout moves the stripe's sidebar button up beside the window buttons.
      toolStripe: config.toolStripe === false || titlebar === "inside" ? "off" : "on",
      // Windows and Linux keep their system title bar, so the layouts are macOS only.
      titlebar,
      // Only macOS windows are transparent; see set_vibrancy in main.rs.
      vibrancy: config.vibrancy && macTitlebar ? "on" : "off",
      // Inter's features only suit Inter, so another interface font gets its own defaults.
      uiFont: config.fonts?.ui ? "custom" : "bundled",
    });
    // The backend allows only plain family names, so quoting one is safe.
    for (const [role, variable] of [
      ["ui", "--sans"],
      ["mono", "--mono"],
      ["terminal", "--terminal-mono"],
    ] as const) {
      const name = config.fonts?.[role];
      if (name) root.setProperty(variable, `"${name}", var(${variable}-default)`);
      else root.removeProperty(variable);
    }
  }, [config]);
  const keymap = useMemo(() => config?.keymap ?? [], [config]);
  const value = useMemo(
    () => ({ config, theme, keymap, dir, error }),
    [config, theme, keymap, dir, error],
  );
  return <ConfigContext.Provider value={value}>{children}</ConfigContext.Provider>;
}

export function useConfig() {
  const state = useContext(ConfigContext);
  if (!state) throw new Error("ConfigProvider is required.");
  return state;
}
export const useTheme = () => ({ theme: useConfig().theme });
