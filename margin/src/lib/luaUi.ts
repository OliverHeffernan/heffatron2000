import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "./api";
import { showContextMenu, type MenuEntry } from "./contextMenu";
import type { LuaRun } from "./paletteApi";

/** Text or an icon with its colours and look, as init.lua's functions drew it. */
export interface Part {
  text: string | null;
  /** A name from the backend's ICONS list, or a Nerd Font glyph. */
  icon: string | null;
  /** A theme colour name, such as "accent", or "#rrggbb". */
  fg: string | null;
  bg: string | null;
  style: "pill" | "badge" | "mode" | "keys" | "code" | "button" | null;
  bold: boolean;
  small: boolean;
  grow: boolean;
  tooltip: Tooltip | null;
  link: string | null;
  thread: string | null;
  /** The on_click function, for `clickItem`. */
  click: number | null;
  /** The right-click menu, for `openMenu`. */
  menu: number | null;
  parts: Part[];
}
/** Plain text, rows like a card's, or a function's rows asked for when it opens. */
export type Tooltip =
  | { kind: "text"; text: string }
  | { kind: "rows"; rows: Segment[] }
  | { kind: "lazy"; id: number };
export type LuaMenuItem =
  | { kind: "separator" }
  | { kind: "item"; text: string; enabled: boolean; checked: boolean | null; run: number | null }
  | { kind: "submenu"; text: string; enabled: boolean; items: LuaMenuItem[] };
/** Something a part or row can do when clicked, held or right-clicked. */
export type Interactive = Pick<Part, "tooltip" | "link" | "thread" | "click" | "menu">;
/** A status bar segment, or a row of a card. */
export interface Segment {
  parts: Part[];
  style: "heading" | "code" | null;
  indent: boolean;
  separator: boolean;
  tooltip: Tooltip | null;
  link: string | null;
  thread: string | null;
  click: number | null;
  menu: number | null;
  /** The Lua error drawing it raised. */
  error: string | null;
}
export interface Rendered {
  statusbar: { left: Segment[]; right: Segment[] };
  /** The title band, shown on macOS when heffatron.titlebar.layout is "band". */
  titlebar: { left: Segment[]; center: Segment[]; right: Segment[] };
  /** The bar above the sidebar's workspaces. */
  sidebarHeader: { left: Segment[]; right: Segment[] };
  /** Rows by thread ID; no rows hides the card. */
  chatCards: Record<string, Segment[]>;
  workspaceTooltips: Record<string, Segment[]>;
  /** Each workspace's entry in the sidebar. */
  workspaceRows: Record<string, Segment[]>;
}

/** Null until the config draws something, and always in the browser demo, where the
 *  built-in components show instead. */
let rendered: Rendered | null = null;
const listeners = new Set<() => void>();

export function useRendered(): Rendered | null {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => rendered,
  );
}

interface Request {
  screen: unknown;
  cards: string[];
  tooltips: string[];
}
let running = false;
let next: Request | null = null;

/** Draws the status bar, cards and tooltips with init.lua's functions. Requests made
 *  while one runs are coalesced into the latest. */
export function renderUi(request: Request) {
  if (!desktop) return;
  next = request;
  if (running) return;
  running = true;
  void (async () => {
    while (next) {
      const current = next;
      next = null;
      try {
        const result = await invoke<Rendered | null>("ui_render", { ...current });
        if (result) {
          rendered = result;
          listeners.forEach((listener) => listener());
        }
      } catch {
        // The last drawing stays; the next change tries again.
      }
    }
    running = false;
  })();
}

/** What running a Lua function from the UI needs from the window: the screen it sees, the
 *  folder relative paths start from, and how to apply what it asked for. */
export interface UiHost {
  layout: () => unknown;
  folder: () => string | undefined;
  /** The device of the workspace on screen, whose daemon checks the actions. */
  device: () => string | undefined;
  apply: (run: LuaRun) => Promise<void>;
  fail: (message: string) => void;
}
let host: UiHost | null = null;
export function setUiHost(next: UiHost) {
  host = next;
}

/** Runs an item's on_click (with the click), or a chosen menu item's function. */
export function clickItem(id: number, event?: { button: "left" | "middle" | "right"; shift: boolean; ctrl: boolean; alt: boolean; meta: boolean }) {
  if (!desktop || !host) return;
  const { layout, folder, device, apply, fail } = host;
  void invoke<LuaRun>("ui_click", { id, event: event ?? null, layout: layout(), folder: folder(), device: device() })
    .then(apply)
    .catch((failure) => fail(String(failure)));
}

/** The click's button and modifiers, as on_click gets them. */
export function clickEvent(event: { button: number; shiftKey: boolean; ctrlKey: boolean; altKey: boolean; metaKey: boolean }) {
  return {
    button: (["left", "middle", "right"] as const)[event.button] ?? "left",
    shift: event.shiftKey,
    ctrl: event.ctrlKey,
    alt: event.altKey,
    meta: event.metaKey,
  };
}

function entries(items: LuaMenuItem[]): MenuEntry[] {
  return items.map((item): MenuEntry => {
    if (item.kind === "separator") return "separator";
    if (item.kind === "submenu") return { text: item.text, enabled: item.enabled, items: entries(item.items) };
    const run = item.run;
    return {
      text: item.text,
      enabled: item.enabled,
      checked: item.checked ?? undefined,
      action: run === null ? undefined : () => clickItem(run),
    };
  });
}

/** Shows an item's menu as a native context menu at a point in the window. */
export async function openMenu(id: number, x: number, y: number, before: MenuEntry[] = []) {
  if (!desktop || !host) return;
  try {
    const items = await invoke<LuaMenuItem[]>("ui_menu", { id, layout: host.layout() });
    const all: MenuEntry[] = [...before, ...(before.length && items.length ? ["separator" as const] : []), ...entries(items)];
    if (all.length) await showContextMenu(all, x, y);
  } catch (failure) {
    host.fail(String(failure));
  }
}

/** A tooltip given as a function, worked out as it opens. */
export function lazyTooltip(id: number): Promise<Tooltip> {
  if (!desktop || !host) return Promise.resolve({ kind: "rows", rows: [] });
  return invoke<Tooltip>("ui_tooltip", { id, layout: host.layout() });
}
