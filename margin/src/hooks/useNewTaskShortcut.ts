import { useEffect } from "react";

/** Cmd+N / Ctrl+N opens the new-task popup, unless another dialog is open. */
export function useNewTaskShortcut(loaded: boolean, open: () => void) {
  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      const command = (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey;
      if (!command || event.key.toLowerCase() !== "n") return;
      event.preventDefault();
      if (!event.repeat && loaded && !document.querySelector("dialog[open]")) open();
    };
    window.addEventListener("keydown", shortcut, true);
    return () => window.removeEventListener("keydown", shortcut, true);
  }, [loaded]);
}
