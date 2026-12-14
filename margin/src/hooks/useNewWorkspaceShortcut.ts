import { useEffect } from "react";

/** Cmd+N / Ctrl+N opens a new workspace, unless a dialog is open. */
export function useNewWorkspaceShortcut(loaded: boolean, open: () => void) {
  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      const command = (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey;
      if (!command || event.key.toLowerCase() !== "n") return;
      event.preventDefault();
      if (!event.repeat && loaded && !document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]')) open();
    };
    window.addEventListener("keydown", shortcut, true);
    return () => window.removeEventListener("keydown", shortcut, true);
  }, [loaded]);
}
