import { describe, expect, it } from "vitest";
import { builtInThemes, deleteCustomTheme, readThemePreferences, saveCustomTheme, validCustomTheme, type Theme } from "./themes";

const custom = (): Theme => ({ ...structuredClone(builtInThemes[0]), id: "custom-ocean", name: " Ocean ", colors: { ...builtInThemes[0].colors, accent: "#123abc" }, terminal: { ...builtInThemes[0].terminal, blue: "#456def" } });

describe("saved themes", () => {
  it("migrates appearance and roundtrips custom interface and terminal colours", () => {
    expect(readThemePreferences(null, "light")).toEqual({ selected: "light", custom: [] });
    const saved = saveCustomTheme({ selected: "light", custom: [] }, custom());
    expect(saved.custom[0].name).toBe("Ocean");
    expect(readThemePreferences(JSON.stringify(saved), "light")).toEqual(saved);
    const replacement = { ...saved.custom[0], colors: { ...saved.custom[0].colors, bg: "#112233" } };
    const edited = saveCustomTheme(saved, replacement);
    expect(edited.custom).toHaveLength(1);
    expect(edited.custom[0].colors.bg).toBe("#112233");
    expect(edited.custom[0].terminal.blue).toBe("#456def");
    expect(builtInThemes[0].colors.accent).toBe("#c3d0ad");
    expect(deleteCustomTheme(edited, replacement.id)).toEqual({ selected: "dark", custom: [] });
    expect(deleteCustomTheme({ ...edited, selected: "light" }, replacement.id).selected).toBe("light");
  });

  it("rejects incomplete palettes, invalid CSS colours, blank names and built-in overrides", () => {
    const invalid = [
      { ...custom(), name: " " }, { ...custom(), id: "dark" },
      { ...custom(), colors: { ...custom().colors, accent: "red;--bg:black" } },
      { ...custom(), terminal: { ...custom().terminal, blue: "#fff" } },
      { ...custom(), terminal: {} }, { ...custom(), scheme: "system" },
    ];
    for (const value of invalid) {
      expect(validCustomTheme(value)).toBe(false);
      expect(readThemePreferences(JSON.stringify({ selected: value.id, custom: [value] }), null)).toEqual({ selected: "dark", custom: [] });
      expect(() => saveCustomTheme({ selected: "dark", custom: [] }, value as Theme)).toThrow();
    }
    expect(readThemePreferences("{", "light").selected).toBe("light");
    expect(readThemePreferences(JSON.stringify({ selected: "missing", custom: [custom(), custom()] }), null).custom).toHaveLength(1);
  });
});
