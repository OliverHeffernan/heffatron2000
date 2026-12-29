import { useSyncExternalStore } from "react";

/** The keyboard covers at least this much of the screen when it is up; a hardware
 *  keyboard's shortcut bar covers less. */
const keyboardHeight = 150;
let keyboardUp = false;
const listeners = new Set<() => void>();

/** Keeps the app the height of what is visible on a phone or tablet. iOS lays the page out
 *  at the full screen height and lets the on-screen keyboard cover the bottom, which would
 *  hide the composer and the end of a terminal, so the app shrinks to the visible part and
 *  the page stays scrolled to the top. */
export function followViewport() {
  const view = window.visualViewport;
  if (!view) return;
  const root = document.documentElement;
  const update = () => {
    root.style.setProperty("--app-height", `${view.height}px`);
    const up = window.innerHeight - view.height > keyboardHeight;
    root.dataset.keyboard = up ? "up" : "down";
    if (window.scrollY) window.scrollTo(0, 0);
    if (up !== keyboardUp) {
      keyboardUp = up;
      for (const listener of listeners) listener();
    }
  };
  view.addEventListener("resize", update);
  view.addEventListener("scroll", update);
  update();
}

/** Whether the on-screen keyboard is showing, which it is not with a hardware keyboard. */
export function useKeyboardUp() {
  return useSyncExternalStore(
    (changed) => {
      listeners.add(changed);
      return () => void listeners.delete(changed);
    },
    () => keyboardUp,
  );
}
