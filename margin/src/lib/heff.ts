/** Entry points for Heff, the floating meta-agent, for anything outside its window to
 *  call, such as command palette commands ("Heff: open", "Heff: clear context"). Each is
 *  a window event the always-mounted Heff component handles, so callers need no access
 *  to its state. */

/** Heff's thread ID in the backend. */
export const HEFF_ID = "heff";

export const heffEvents = {
  open: "heff:open",
  close: "heff:close",
  toggle: "heff:toggle",
  clear: "heff:clear-request",
  /** Sent by the app after it applies a batch of Heff's app actions: detail is HeffApplied. */
  applied: "heff:applied",
} as const;

/** What one of Heff's batches changed: the panes it touched, for the exit animation. */
export interface HeffApplied {
  panes: string[];
}

const send = (name: string, detail?: unknown) =>
  window.dispatchEvent(new CustomEvent(name, { detail }));

/** Shows Heff's floating window, with its conversation as it was. */
export const openHeff = () => send(heffEvents.open);
/** Hides Heff's window; the conversation is kept. */
export const closeHeff = () => send(heffEvents.close);
export const toggleHeff = () => send(heffEvents.toggle);
/** Asks the user to confirm clearing Heff's context; only their confirmation clears it. */
export const requestHeffClear = () => send(heffEvents.clear);
export const heffApplied = (applied: HeffApplied) => send(heffEvents.applied, applied);

/** The fenced blocks Heff's answers end with, which the user does not read. */
const blocks = /```(?:app-actions|send-message|sub-threads|request-secret)[^\n]*\n[\s\S]*?(?:```|$)/g;
/** An answer as the user reads it, and whether it carried actions. */
export function readable(text: string): { text: string; acted: boolean } {
  const stripped = text.replace(blocks, "");
  return { text: stripped.trim(), acted: stripped.length !== text.length };
}

/** Said as Heff's window flies off to do what was asked. */
const phrases = [
  "right on it…",
  "on it…",
  "consider it done…",
  "say no more…",
  "leave it with me…",
  "already moving…",
  "done and dusted…",
  "making it so…",
  "as you wish…",
  "coming right up…",
];
let lastPhrase = -1;
/** A phrase from the set, never the same one twice in a row. */
export function nextPhrase() {
  let index = Math.floor(Math.random() * (phrases.length - 1));
  if (index >= lastPhrase && lastPhrase >= 0) index += 1;
  lastPhrase = index;
  return phrases[index];
}
