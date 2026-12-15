import { useEffect } from "react";
import { matchesShortcut } from "../lib/shortcuts";

/** The `new_workspace` shortcut opens a new workspace, unless a dialog is open. */
export function useNewWorkspaceShortcut(loaded: boolean, shortcut: string, open: () => void) {
  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      if (!matchesShortcut(event, shortcut)) return;
      event.preventDefault();
      if (!event.repeat && loaded && !document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]')) open();
    };
    window.addEventListener("keydown", keydown, true);
    return () => window.removeEventListener("keydown", keydown, true);
  }, [loaded, shortcut]);
}
