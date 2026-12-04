import { LogicalPosition } from "@tauri-apps/api/dpi";
import { Menu } from "@tauri-apps/api/menu";
import { desktop } from "./api";

export type MenuEntry =
  | { text: string; action: () => void; enabled?: boolean }
  | "separator";

/** Shows a native context menu at a point in the window. The browser demo has none. */
export async function showContextMenu(entries: MenuEntry[], x: number, y: number) {
  if (!desktop) return;
  const menu = await Menu.new({
    items: entries.map((entry) =>
      entry === "separator"
        ? { item: "Separator" as const }
        : { text: entry.text, enabled: entry.enabled ?? true, action: entry.action },
    ),
  });
  await menu.popup(new LogicalPosition(x, y));
}
