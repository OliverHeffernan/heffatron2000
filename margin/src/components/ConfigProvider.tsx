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
    // Unset, optional colours fall back to the stylesheet's, such as --canvas from --bg.
    for (const key of optionalColors) if (!theme.colors[key]) root.style.removeProperty(`--${key}`);
    for (const [key, value] of Object.entries(theme.terminal))
      root.style.setProperty(`--terminal-${key}`, value);
  }, [theme]);
  useLayoutEffect(() => {
    // Without a config, such as in the browser demo, the stylesheet's default applies.
    if (!config) return;
    const root = document.documentElement.style;
    root.setProperty("--font-scale", String(config.fontScale));
    if (config.chatFullWidth) root.setProperty("--chat-width", "none");
    else root.removeProperty("--chat-width");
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
