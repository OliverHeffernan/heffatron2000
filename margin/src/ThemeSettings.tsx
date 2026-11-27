import { createContext, useContext, useEffect, useLayoutEffect, useState, type ReactNode } from "react";
import { builtInThemes, colorLabels, deleteCustomTheme, isColor, readThemePreferences, saveCustomTheme, terminalLabels, themeStorageKey, validCustomTheme, type Theme, type ThemePreferences } from "./themes";
import "./ThemeSettings.css";

const ThemeContext = createContext<{
  theme: Theme;
  preferences: ThemePreferences;
  change: (update: (previous: ThemePreferences) => ThemePreferences) => void;
  preview: (theme: Theme | null) => void;
  storageError: string;
} | null>(null);

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [preferences, change] = useState(() => {
    try { return readThemePreferences(localStorage.getItem(themeStorageKey), localStorage.getItem("margin.theme")); }
    catch { return readThemePreferences(null, null); }
  });
  const [preview, setPreview] = useState<Theme | null>(null);
  const [storageError, setStorageError] = useState("");
  const theme = preview ?? [...builtInThemes, ...preferences.custom].find(item => item.id === preferences.selected) ?? builtInThemes[0];
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = theme.scheme;
    root.dataset.themeName = theme.id;
    root.style.colorScheme = theme.scheme;
    for (const [key, value] of Object.entries(theme.colors)) root.style.setProperty(`--${key}`, value);
    for (const [key, value] of Object.entries(theme.terminal)) root.style.setProperty(`--terminal-${key}`, value);
  }, [theme]);
  useEffect(() => {
    try { localStorage.setItem(themeStorageKey, JSON.stringify(preferences)); setStorageError(""); }
    catch { setStorageError("Theme storage is unavailable. Changes apply for this session only."); }
  }, [preferences]);
  return <ThemeContext.Provider value={{ theme, preferences, change, preview: setPreview, storageError }}>{children}</ThemeContext.Provider>;
}
export function useTheme() {
  const state = useContext(ThemeContext);
  if (!state) throw new Error("ThemeProvider is required.");
  return state;
}

export function ThemeSettings() {
  const { theme, preferences, change, preview, storageError } = useTheme();
  const [draft, setDraft] = useState<Theme | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [notice, setNotice] = useState("");
  useEffect(() => () => preview(null), [preview]);
  const update = (next: Theme) => {
    setDraft(next);
    if (validCustomTheme(next)) preview(next);
  };
  const cancel = () => { setDraft(null); preview(null); };
  const edit = (copy: boolean) => {
    const next = structuredClone(theme);
    if (copy) { next.id = `custom-${crypto.randomUUID()}`; next.name = `${theme.name} custom`; }
    update(next);
    setNotice("");
    setConfirmDelete(false);
  };
  const fields = (group: "colors" | "terminal") => Object.entries(group === "colors" ? colorLabels : terminalLabels).map(([key, label]) => {
    const value = (draft![group] as Record<string, string>)[key];
    const fieldLabel = group === "terminal" ? `Terminal ${label.toLowerCase()}` : label;
    const setColor = (value: string) => update({ ...draft!, [group]: { ...draft![group], [key]: value } });
    return <label className="theme-color" key={key}>
      <span>{label}</span>
      <input type="color" aria-label={`${fieldLabel} colour picker`} value={isColor(value) ? value : "#000000"} onChange={event => setColor(event.target.value)} />
      <input type="text" aria-label={`${fieldLabel} colour`} value={value} maxLength={7} spellCheck={false} aria-invalid={!isColor(value)} onChange={event => setColor(event.target.value)} />
    </label>;
  });
  return <section className="theme-settings" aria-label="Themes">
    <div className="theme-selection">
      <label>Theme<select aria-label="Theme" value={preferences.selected} onChange={event => {
        const selected = event.target.value;
        cancel(); setConfirmDelete(false); setNotice("");
        change(previous => ({ ...previous, selected }));
      }}>
        <optgroup label="Built-in">{builtInThemes.map(theme => <option key={theme.id} value={theme.id}>{theme.name}</option>)}</optgroup>
        {preferences.custom.length > 0 && <optgroup label="Custom">{preferences.custom.map(theme => <option key={theme.id} value={theme.id}>{theme.name}</option>)}</optgroup>}
      </select></label>
      {!draft && <div className="row theme-actions">
        <button type="button" onClick={() => edit(true)}>Create custom theme</button>
        {preferences.custom.some(item => item.id === preferences.selected) && <>
          <button type="button" onClick={() => edit(false)}>Edit</button>
          <button type="button" onClick={() => setConfirmDelete(true)}>Delete</button>
        </>}
      </div>}
    </div>
    {theme.id === "ice-cold" && <p className="caption">Your Neovim syntax colours, with matching dark surfaces. The original theme leaves the background transparent and does not define ANSI colours; terminal defaults are adapted here. Your Neovim config is unchanged.</p>}
    {confirmDelete && <div className="theme-delete" role="group" aria-label="Confirm theme deletion">
      <span>Delete this custom theme?</span>
      <button type="button" onClick={() => { change(previous => deleteCustomTheme(previous, preferences.selected)); setConfirmDelete(false); setNotice("Custom theme deleted."); }}>Delete theme</button>
      <button type="button" onClick={() => setConfirmDelete(false)}>Cancel</button>
    </div>}
    {draft && <form className="theme-editor" onSubmit={event => {
      event.preventDefault();
      if (!validCustomTheme(draft)) return;
      change(previous => saveCustomTheme(previous, draft));
      cancel(); setNotice("Theme applied.");
    }}>
      <div className="theme-editor-heading"><span className="caption">Live preview · save to keep your changes</span><button type="button" className="text-button" onClick={cancel}>Cancel editing</button></div>
      <div className="theme-identity">
        <label>Name<input autoFocus aria-label="Theme name" value={draft.name} required maxLength={80} onChange={event => update({ ...draft, name: event.target.value })} /></label>
        <label>Colour scheme<select aria-label="Theme colour scheme" value={draft.scheme} onChange={event => update({ ...draft, scheme: event.target.value as Theme["scheme"] })}><option value="dark">Dark</option><option value="light">Light</option></select></label>
      </div>
      <details open><summary>Interface & syntax</summary><div className="theme-colors">{fields("colors")}</div></details>
      <details><summary>Terminal palette</summary><p className="caption">Sets terminal defaults. Your shell and Neovim configuration remain in control of their own colours.</p><div className="theme-colors">{fields("terminal")}</div></details>
      {!validCustomTheme(draft) && <p className="caption" role="status">Use a theme name and six-digit hex colours, such as #82aaff.</p>}
      <div className="row"><button type="submit" className="primary" disabled={!validCustomTheme(draft)}>Save theme</button><button type="button" onClick={cancel}>Cancel</button></div>
    </form>}
    {storageError && <p className="banner error" role="alert">{storageError}</p>}
    {notice && <p className="caption" role="status">{notice}</p>}
  </section>;
}
