import { LogicalPosition } from "@tauri-apps/api/dpi";
import { Menu, type MenuOptions } from "@tauri-apps/api/menu";
import { desktop } from "./api";

export type MenuEntry =
  | { text: string; action?: () => void; enabled?: boolean; checked?: boolean }
  | { text: string; items: MenuEntry[]; enabled?: boolean }
  | "separator";

type Option = NonNullable<MenuOptions["items"]>[number];

/** A native menu entry: an item, a checkable item (with `checked`) or a submenu. */
function option(entry: MenuEntry): Option {
  if (entry === "separator") return { item: "Separator" };
  const enabled = entry.enabled ?? true;
  if ("items" in entry) return { text: entry.text, enabled, items: entry.items.map(option) };
  const { text, action, checked } = entry;
  return checked === undefined ? { text, enabled, action } : { text, enabled, action, checked };
}

/** Shows a native context menu at a point in the window. The browser demo has none. */
export async function showContextMenu(entries: MenuEntry[], x: number, y: number) {
  if (!desktop) return;
  const menu = await Menu.new({ items: entries.map(option) });
  await menu.popup(new LogicalPosition(x, y));
}
