import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "./api";

/** Text or an icon with its colours and look, as init.lua's functions drew it. */
export interface Part {
  text: string | null;
  /** A name from the backend's ICONS list, or a Nerd Font glyph. */
  icon: string | null;
  /** A theme colour name, such as "accent", or "#rrggbb". */
  fg: string | null;
  bg: string | null;
  style: "pill" | "badge" | "mode" | "keys" | "code" | null;
  bold: boolean;
  small: boolean;
  grow: boolean;
  title: string | null;
  link: string | null;
  thread: string | null;
  parts: Part[];
}
/** A status bar segment, or a row of a card. */
export interface Segment {
  parts: Part[];
  style: "heading" | "code" | null;
  indent: boolean;
  separator: boolean;
  title: string | null;
  link: string | null;
  thread: string | null;
  /** The Lua error drawing it raised. */
  error: string | null;
}
export interface Rendered {
  statusbar: { left: Segment[]; right: Segment[] };
  /** Rows by thread ID; no rows hides the card. */
  chatCards: Record<string, Segment[]>;
  workspaceTooltips: Record<string, Segment[]>;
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
