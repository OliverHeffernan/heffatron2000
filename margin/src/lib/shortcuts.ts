/** A navigation mode, by the letter `heffatron.keymap.set` takes. PROMPT is `i`, as in
 *  Vim's insert mode, since `p` is PANES. */
export type Mode = "w" | "p" | "c" | "t" | "i" | "b" | "s" | "l";
export const modeNames: Record<Mode, string> = {
  w: "WORKSPACES",
  p: "PANES",
  c: "CHAT",
  t: "TERMINAL",
  i: "PROMPT",
  b: "BROWSER",
  s: "SEARCH",
  l: "LIST",
};
const modeLetters: Record<string, Mode> = {
  workspaces: "w",
  panes: "p",
  chat: "c",
  terminal: "t",
  prompt: "i",
  browser: "b",
  search: "s",
  list: "l",
};
export const modeLetter = (mode: string): Mode | undefined => modeLetters[mode];

/** One key binding from the config: in one mode, a chord of keys in canonical Vim
 *  notation (such as ["<C-s>", "h"]) that runs a built-in action or a Lua function. */
export interface Binding {
  mode: Mode;
  keys: string[];
  action: string | null;
  function: number | null;
  desc: string | null;
}
export type Keymap = Binding[];

/** CHAT-mode motions. */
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
  "chat_page_down",
  "chat_page_up",
  "chat_next_message",
  "chat_previous_message",
] as const;
export type ChatMotion = (typeof chatMotions)[number];

/** BROWSER-mode actions, which a browser tab runs on its page or its bar. */
export const browserActions = [
  "browser_down",
  "browser_up",
  "browser_left",
  "browser_right",
  "browser_half_down",
  "browser_half_up",
  "browser_page_down",
  "browser_page_up",
  "browser_top",
  "browser_bottom",
  "browser_back",
  "browser_forward",
  "browser_reload",
  "browser_address",
  "browser_copy_url",
  "browser_zoom_in",
  "browser_zoom_out",
  "browser_zoom_reset",
  "browser_search",
  "browser_search_backward",
  "browser_next_match",
  "browser_previous_match",
  "browser_hints",
] as const;
export type BrowserAction = (typeof browserActions)[number];

/** The navigation mode a focused element belongs to: WORKSPACES > PANES > widget > PROMPT,
 *  and LIST in the command palette. A browser tab is BROWSER while the app has the
 *  keyboard and PROMPT while its page does. */
export function navigationMode(target: Element): string | null {
  if (target.closest(".palette")) return "list";
  if (target.closest(".chat-search")) return "search";
  if (target.closest(".composer")) return "prompt";
  // Text boxes in the sidebar and tab bars, such as a tab's new name, type like PROMPT.
  if (target.closest('.sidebar, [role="tablist"]') && target.matches("input, textarea")) return "prompt";
  if (target.closest(".sidebar")) return "workspaces";
  // A browser tab's find box and link hints take typed keys like the chat's find box;
  // its address bar, and its page while the page has the keyboard, are PROMPT.
  if (target.closest(".browser-find, .browser-hint-keys")) return "search";
  if (target.closest(".browser-bar") && target.matches("input")) return "prompt";
  if (target.closest(".browser-page-keys")) return "prompt";
  if (target.closest('[role="tablist"]')) return "panes";
  const widget = target.closest<HTMLElement>("[data-widget]")?.dataset.widget;
  if (widget) return widget;
  // Any other text box, such as Heff's, types text like the chat box does.
  if (target.closest('textarea, input:not([type="checkbox"], [type="radio"], [type="button"])')) return "prompt";
  return null;
}

const named: Record<string, string> = {
  Enter: "CR",
  Escape: "Esc",
  Tab: "Tab",
  " ": "Space",
  Backspace: "BS",
  Delete: "Del",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
};
const ignored = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Dead", "Unidentified", "Process", "Fn"]);

/** A key press's name in the canonical Vim notation the backend gives bindings in
 *  (config.rs `parse_keys`): "g", "G", "?", "<C-s>", "<D-S-p>", "<S-Esc>". Null for a
 *  modifier on its own. */
export function keyName(event: KeyboardEvent): string | null {
  if (ignored.has(event.key)) return null;
  const { ctrlKey: ctrl, altKey: alt, metaKey: cmd } = event;
  let shift = event.shiftKey;
  let name = named[event.key] ?? (/^F\d{1,2}$/.test(event.key) ? event.key : null);
  let letter = false;
  if (!name) {
    let char = event.key;
    // Ctrl, Alt (Option on macOS) and Cmd can change the character; the physical key says
    // which it was.
    if ((ctrl || alt || cmd) && /^Key[A-Z]$/.test(event.code)) char = event.code[3];
    else if ((ctrl || alt) && /^Digit\d$/.test(event.code)) char = event.code[5];
    if ([...char].length !== 1) return null;
    if (/[a-z]/i.test(char)) {
      letter = true;
      char = char.toLowerCase();
    } else {
      // A digit or symbol already says whether Shift typed it.
      shift = false;
    }
    name = char === "<" ? "lt" : char;
  }
  if (letter && shift && !(ctrl || alt || cmd)) return name.toUpperCase();
  const prefix = (ctrl ? "C-" : "") + (alt ? "A-" : "") + (cmd ? "D-" : "") + (shift ? "S-" : "");
  if (!prefix && [...name].length === 1) return name;
  return `<${prefix}${name}>`;
}

/** The keys bound to `action`, in `mode` when given. */
export function keysFor(keymap: Keymap, action: string, mode?: Mode): string[] | undefined {
  return keymap.find((binding) => binding.action === action && (!mode || binding.mode === mode))?.keys;
}

/** Whether a single key press is all of `action`'s binding in `mode`, for menus that
 *  handle their own keys. */
export function matchesAction(event: KeyboardEvent, keymap: Keymap, mode: Mode, action: string) {
  const name = keyName(event);
  return keymap.some(
    (binding) => binding.mode === mode && binding.action === action && binding.keys.length === 1 && binding.keys[0] === name,
  );
}

const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
const symbols: Record<string, string> = mac
  ? { C: "⌃", A: "⌥", D: "⌘", S: "⇧" }
  : { C: "Ctrl+", A: "Alt+", D: "Win+", S: "Shift+" };
const keyNames: Record<string, string> = {
  Space: "Space",
  CR: "↵",
  Esc: "Esc",
  Tab: "⇥",
  BS: "⌫",
  Del: "⌦",
  Up: "↑",
  Down: "↓",
  Left: "←",
  Right: "→",
  lt: "<",
  gt: ">",
};

/** Keys as shown beside a command, such as ⌘⇧P, or ⌃S H for a chord. */
export function formatKeys(keys: string[] | undefined): string {
  if (!keys) return "";
  return keys
    .map((key) => {
      const match = /^<((?:[CADS]-)*)(.+)>$/.exec(key);
      if (!match) return /^[a-z]$/.test(key) ? key.toUpperCase() : /^[A-Z]$/.test(key) ? `${symbols.S}${key}` : key;
      const modifiers = match[1].split("-").filter(Boolean).map((letter) => symbols[letter]).join("");
      const name = match[2];
      return modifiers + (keyNames[name] ?? (name.length === 1 ? name.toUpperCase() : name));
    })
    .join(" ");
}
