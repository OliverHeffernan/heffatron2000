export type ShortcutName =
  | "next_thread" | "previous_thread" | "enter" | "back"
  | "pane_left" | "pane_down" | "pane_up" | "pane_right"
  | "move_pane_left" | "move_pane_down" | "move_pane_up" | "move_pane_right"
  | "split_left" | "split_down" | "split_up" | "split_right"
  | "previous_tab" | "next_tab" | "chat_down" | "chat_up" | "prompt_send" | "terminal_back";

export type ShortcutMap = Record<ShortcutName, string>;
export const defaultShortcuts: ShortcutMap = {
  next_thread: "j", previous_thread: "k", enter: "enter", back: "escape",
  pane_left: "h", pane_down: "j", pane_up: "k", pane_right: "l",
  move_pane_left: "shift+h", move_pane_down: "shift+j", move_pane_up: "shift+k", move_pane_right: "shift+l",
  split_left: "ctrl+h", split_down: "ctrl+j", split_up: "ctrl+k", split_right: "ctrl+l",
  previous_tab: "y", next_tab: "o", chat_down: "j", chat_up: "k", prompt_send: "enter",
  terminal_back: "shift+escape",
};

/** The navigation mode a focused element belongs to: THREADS > PANES > widget > PROMPT. */
export function navigationMode(target: Element): string | null {
  if (target.closest(".composer")) return "prompt";
  if (target.closest(".sidebar")) return "threads";
  if (target.closest('[role="tablist"]')) return "panes";
  const widget = target.closest<HTMLElement>("[data-widget]")?.dataset.widget;
  return widget === "conversation" ? "chat" : widget ?? null;
}

export function matchesShortcut(event: KeyboardEvent, shortcut: string): boolean {
  const parts = shortcut.toLowerCase().split("+");
  const key = (event.key === " " ? "space" : event.key).toLowerCase();
  const wanted = parts.pop();
  const modifiers = new Set(parts.map(part => part === "control" ? "ctrl" : part === "cmd" ? "meta" : part));
  return key === (wanted === "esc" ? "escape" : wanted)
    && event.ctrlKey === modifiers.has("ctrl")
    && event.metaKey === modifiers.has("meta")
    && event.shiftKey === modifiers.has("shift")
    && event.altKey === modifiers.has("alt");
}
