import { useEffect, useRef, useSyncExternalStore } from "react";
import { keyName, modeLetter, navigationMode, type Binding, type Keymap, type Mode } from "./shortcuts";

/** What an action's handler is told about the key press that ran it. */
export interface KeyContext {
  /** The last key of the chord. */
  event: KeyboardEvent;
  /** The element focused when the chord was typed. */
  target: Element | null;
  mode: Mode;
}
/** Does an action and returns true, or returns false when it does not apply here, such as
 *  in a workspace not on screen; then the next handler gets a turn. */
export type KeyHandler = (context: KeyContext) => boolean;

const handlers = new Map<string, Set<KeyHandler>>();

/** Lets `action` run `handler` while the calling component is mounted. */
export function useKeyAction(action: string, handler: KeyHandler) {
  useKeyActions({ [action]: handler });
}

/** `useKeyAction` for several actions at once. */
export function useKeyActions(actions: Record<string, KeyHandler>) {
  const latest = useRef(actions);
  latest.current = actions;
  const names = Object.keys(actions).join(" ");
  useEffect(() => {
    const calls = Object.keys(latest.current).map((action) => {
      const call: KeyHandler = (context) => latest.current[action]?.(context) ?? false;
      const set = handlers.get(action) ?? new Set();
      handlers.set(action, set);
      set.add(call);
      return () => void set.delete(call);
    });
    return () => calls.forEach((remove) => remove());
  }, [names]);
}

/** Focuses inside a tab's widget, as going down into it does: a chat's log or a
 *  terminal's input. */
export function enterWidget(tabId?: string | null) {
  const host = tabId ? document.getElementById(`widget-${tabId}`) : null;
  if (!host) return false;
  // Without preventScroll the browser scrolls the tall message log to its top.
  const target = host.querySelector<HTMLElement>(".messages, .xterm textarea") ?? host;
  target.focus({ preventScroll: true });
  return true;
}

/** Runs a built-in action as if its keys were typed; false when nothing handled it. */
export function runAction(action: string, context: KeyContext): boolean {
  for (const handler of handlers.get(action) ?? []) if (handler(context)) return true;
  return false;
}

// The chord typed so far, shown in the status bar.
let pending: { keys: string[]; mode: Mode; target: Element | null } | null = null;
let timer: number | undefined;
const listeners = new Set<() => void>();
let shown: string[] = [];
function setPending(next: typeof pending) {
  pending = next;
  window.clearTimeout(timer);
  shown = next?.keys ?? [];
  for (const listener of listeners) listener();
}
/** The keys of the chord being typed, empty when there is none. */
export function usePendingChord(): string[] {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => shown,
  );
}

/** Each xterm registers how to type into it, so keys a chord swallowed can be replayed. */
const terminalInputs = new WeakMap<Element, (data: string) => void>();
export function registerTerminalInput(element: Element, input: (data: string) => void) {
  terminalInputs.set(element, input);
  return () => void terminalInputs.delete(element);
}
/** Types `data` into the terminal drawn in `element`, as if typed there. */
export function inputTerminal(element: Element, data: string) {
  terminalInputs.get(element)?.(data);
}

const terminalKeys: Record<string, string> = {
  "<CR>": "\r",
  "<Esc>": "\x1b",
  "<Tab>": "\t",
  "<BS>": "\x7f",
  "<Space>": " ",
  "<lt>": "<",
  "<Up>": "\x1b[A",
  "<Down>": "\x1b[B",
  "<Right>": "\x1b[C",
  "<Left>": "\x1b[D",
};
/** What a key types into a terminal, if anything. */
function terminalText(key: string): string | undefined {
  if ([...key].length === 1) return key;
  if (terminalKeys[key]) return terminalKeys[key];
  const ctrl = /^<C-([a-z])>$/.exec(key);
  if (ctrl) return String.fromCharCode(ctrl[1].charCodeAt(0) - 96);
  const alt = /^<A-(.)>$/.exec(key);
  if (alt) return `\x1b${alt[1]}`;
}

/** Sends keys a chord held back to where they would have gone, as Vim does when typed
 *  keys turn out not to be a mapping: a terminal, or a text field. */
function replay(keys: string[], target: Element | null) {
  for (let element = target; element; element = element.parentElement) {
    const input = terminalInputs.get(element);
    if (input) {
      input(keys.map((key) => terminalText(key) ?? "").join(""));
      return;
    }
  }
  if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) return;
  target.focus();
  for (const key of keys) {
    if (key === "<BS>") document.execCommand("delete");
    else {
      const text = key === "<CR>" && target instanceof HTMLTextAreaElement ? "\n" : terminalText(key);
      // insertText goes through the field's undo stack and React's change events.
      if (text && text.length === 1 && text >= " ") document.execCommand("insertText", false, text);
    }
  }
}

interface KeymapOptions {
  keymap: Keymap;
  /** Milliseconds to wait for the next key of a chord; null waits for ever. */
  timeout: number | null;
  /** The mode when focus is on nothing that has one, such as the page itself. */
  fallbackMode: () => string;
  /** Runs a binding's Lua function. */
  runFunction: (binding: Binding, context: KeyContext) => void;
}

const startsWith = (keys: string[], typed: string[]) => typed.every((key, index) => keys[index] === key);
const stop = (event: KeyboardEvent) => {
  event.preventDefault();
  event.stopImmediatePropagation();
};

/** The latest options of the mounted `useKeymap`. */
let current: { current: KeymapOptions } | null = null;

/** Runs the key `name`, typed in `target`, through the keymap: keys that start a chord
 *  wait for the rest, a whole chord runs its action. True when the keymap took the key. */
function press(name: string, target: Element | null, event: KeyboardEvent): boolean {
  if (!current) return false;
  // Menus and pickers keep their own keys.
  if (target?.closest('[role="menu"], [role="listbox"], [role="combobox"]')) return false;
  const { keymap, timeout, fallbackMode, runFunction } = current.current;
  const mode = modeLetter((target && navigationMode(target)) ?? fallbackMode()) ?? "w";
  if (pending && pending.mode !== mode) setPending(null);
  const typed = [...(pending?.keys ?? []), name];
  const found = keymap.filter((binding) => binding.mode === mode && startsWith(binding.keys, typed));
  if (!found.length) {
    if (!pending) return false;
    const held = pending;
    setPending(null);
    // Escape cancels the chord.
    if (name === "<Esc>") return true;
    replay(held.keys, held.target);
    // This key may start a chord of its own.
    return press(name, target, event);
  }
  const whole = found.find((binding) => binding.keys.length === typed.length);
  if (!whole) {
    setPending({ keys: typed, mode, target: pending?.target ?? target });
    if (timeout !== null) {
      const held = pending;
      timer = window.setTimeout(() => {
        setPending(null);
        if (held) replay(held.keys, held.target);
      }, timeout);
    }
    return true;
  }
  const context = { event, target: pending?.target ?? target, mode };
  setPending(null);
  let handled = true;
  if (whole.function !== null) runFunction(whole, context);
  else handled = runAction(whole.action ?? "", context);
  // A single key nothing handled, such as Enter on a button, keeps its usual meaning.
  return handled || typed.length > 1;
}

/** A key a browser tab's page took from the window's own listener, which the backend
 *  caught and named, so it works there as anywhere else. True while it starts a chord. */
export function pressKey(name: string, target: Element | null, repeat: boolean) {
  press(name, target, new KeyboardEvent("keydown", { repeat }));
  return pending !== null;
}

/** Routes every key press through the keymap; keys that match nothing go on as usual. */
export function useKeymap(options: KeymapOptions) {
  const latest = useRef(options);
  latest.current = options;
  useEffect(() => {
    current = latest;
    function keydown(event: KeyboardEvent) {
      if (event.isComposing || event.defaultPrevented) return;
      const name = keyName(event);
      if (!name) return;
      const target = event.target instanceof Element ? event.target : null;
      if (press(name, target, event)) stop(event);
    }
    // The window's capture phase runs before terminals, editors and React's handlers.
    window.addEventListener("keydown", keydown, true);
    return () => {
      window.removeEventListener("keydown", keydown, true);
      setPending(null);
      if (current === latest) current = null;
    };
  }, []);
}
