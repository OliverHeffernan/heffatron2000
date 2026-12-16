export type ShortcutName =
  | "next_workspace"
  | "previous_workspace"
  | "enter"
  | "back"
  | "pane_left"
  | "pane_down"
  | "pane_up"
  | "pane_right"
  | "move_pane_left"
  | "move_pane_down"
  | "move_pane_up"
  | "move_pane_right"
  | "split_left"
  | "split_down"
  | "split_up"
  | "split_right"
  | "previous_tab"
  | "next_tab"
  | "rename_tab"
  | "prompt_send"
  | "terminal_back"
  | "command_palette"
  | "heff"
  | "new_workspace"
  | "new_tab"
  | "close_tab"
  | "list_down"
  | "list_up"
  | "open_split_right"
  | "open_split_down"
  | "open_new_workspace"
  | "copy_message"
  | ChatMotion;
/** CHAT-mode motions, in the order they are matched. */
export const chatMotions = [
  "chat_down",
  "chat_up",
  "chat_half_down",
  "chat_half_up",
  "chat_top",
  "chat_bottom",
  "chat_search",
  "chat_search_backward",
  "chat_next_match",
  "chat_previous_match",
] as const;
export type ChatMotion = (typeof chatMotions)[number];

export type ShortcutMap = Record<ShortcutName, string>;
const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
/** The command modifier: Cmd on macOS, Ctrl elsewhere. The starter keymap.lua files
 *  in src-tauri/config-templates/keymaps set the same keys. */
const mod = mac ? "cmd" : "ctrl";
export const defaultShortcuts: ShortcutMap = {
  next_workspace: "j",
  previous_workspace: "k",
  enter: "enter",
  back: "escape",
  pane_left: "h",
  pane_down: "j",
  pane_up: "k",
  pane_right: "l",
  move_pane_left: "shift+h",
  move_pane_down: "shift+j",
  move_pane_up: "shift+k",
  move_pane_right: "shift+l",
  split_left: "ctrl+h",
  split_down: "ctrl+j",
  split_up: "ctrl+k",
  split_right: "ctrl+l",
  previous_tab: "y",
  next_tab: "o",
  // Unbound unless init.lua sets it.
  rename_tab: "",
  prompt_send: "enter",
  terminal_back: "shift+escape",
  command_palette: `${mod}+shift+p`,
  heff: `${mod}+;`,
  new_workspace: `${mod}+n`,
  new_tab: `${mod}+t`,
  close_tab: `${mod}+w`,
  list_down: "ctrl+j",
  list_up: "ctrl+k",
  open_split_right: `${mod}+enter`,
  open_split_down: `${mod}+shift+enter`,
  open_new_workspace: "alt+enter",
  copy_message: `${mod}+c`,
  chat_down: "j",
  chat_up: "k",
  chat_half_down: "d",
  chat_half_up: "u",
  chat_top: "g g",
  chat_bottom: "shift+g",
  chat_search: "/",
  chat_search_backward: "?",
  chat_next_match: "n",
  chat_previous_match: "shift+n",
};

/** The navigation mode a focused element belongs to: WORKSPACES > PANES > widget > PROMPT. */
export function navigationMode(target: Element): string | null {
  if (target.closest(".chat-search")) return "search";
  if (target.closest(".composer")) return "prompt";
  if (target.closest(".sidebar")) return "workspaces";
  if (target.closest('[role="tablist"]')) return "panes";
  const widget = target.closest<HTMLElement>("[data-widget]")?.dataset.widget;
  return widget ?? null;
}

export function matchesShortcut(event: KeyboardEvent, shortcut: string): boolean {
  const parts = shortcut.toLowerCase().split("+");
  const key = (event.key === " " ? "space" : event.key).toLowerCase();
  const wanted = parts.pop();
  const modifiers = new Set(
    parts.map((part) => (part === "control" ? "ctrl" : part === "cmd" ? "meta" : part)),
  );
  // A symbol such as "?" already says whether Shift was needed to type it.
  const symbol = wanted?.length === 1 && !/[a-z0-9]/.test(wanted);
  return (
    key === (wanted === "esc" ? "escape" : wanted) &&
    event.ctrlKey === modifiers.has("ctrl") &&
    event.metaKey === modifiers.has("meta") &&
    (symbol || event.shiftKey === modifiers.has("shift")) &&
    event.altKey === modifiers.has("alt")
  );
}

/** A shortcut can be a sequence of keys separated by spaces, such as "g g". Given
 *  how many of its keys were already typed, says whether this key finishes it. */
export function matchesSequence(
  event: KeyboardEvent,
  shortcut: string,
  typed: number,
): "done" | "more" | null {
  const steps = shortcut.trim().split(/\s+/);
  if (typed >= steps.length || !matchesShortcut(event, steps[typed])) return null;
  return typed + 1 === steps.length ? "done" : "more";
}

const symbols: Record<string, string> = mac
  ? { ctrl: "⌃", control: "⌃", shift: "⇧", alt: "⌥", meta: "⌘", cmd: "⌘" }
  : { ctrl: "Ctrl+", control: "Ctrl+", shift: "Shift+", alt: "Alt+", meta: "Win+", cmd: "Win+" };
const keyNames: Record<string, string> = {
  space: "Space",
  enter: "↵",
  escape: "Esc",
  esc: "Esc",
  tab: "⇥",
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
};

/** A shortcut as shown beside a command, such as ⌘⇧P, or G G for a sequence. */
export function formatShortcut(shortcut: string): string {
  return shortcut
    .trim()
    .split(/\s+/)
    .map((step) => {
      const parts = step.toLowerCase().split("+");
      const key = parts.pop() ?? "";
      return parts.map((part) => symbols[part] ?? part).join("") + (keyNames[key] ?? key.toUpperCase());
    })
    .join(" ");
}
