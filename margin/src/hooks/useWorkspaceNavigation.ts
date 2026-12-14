import { useEffect } from "react";
import { matchesShortcut, type ShortcutMap } from "../lib/shortcuts";

interface WorkspaceNavigation {
  shortcuts?: ShortcutMap;
  /** Off while loading or while a dialog is open. */
  enabled: boolean;
  mode: string;
  /** The workspaces' IDs, in sidebar order. */
  ids: string[];
  selected: string;
  select: (id: string) => void;
}

const focusSelected = () =>
  document.querySelector<HTMLElement>('.sidebar [aria-current="page"]')?.focus();
const focusActiveTab = () =>
  document
    .querySelector<HTMLElement>('.workspace-view:not([hidden]) [role="tab"][tabindex="0"]')
    ?.focus();

/** WORKSPACES mode: next and previous workspace, and Enter to go down into its panes. */
export function useWorkspaceNavigation(options: WorkspaceNavigation) {
  const { shortcuts, enabled, mode, ids, selected, select } = options;
  useEffect(() => {
    if (!shortcuts || !enabled || mode !== "workspaces") return;
    const keydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]')) {
        return;
      }
      const target = event.target instanceof Element ? event.target : null;
      const control = !!target?.closest(
        'button, a, summary, input, select, textarea, [contenteditable="true"]',
      );
      const match = (name: keyof ShortcutMap) => matchesShortcut(event, shortcuts[name]);
      const step = match("next_workspace") ? 1 : match("previous_workspace") ? -1 : 0;
      if (step && !target?.closest("input, textarea, select")) {
        event.preventDefault();
        event.stopPropagation();
        const index = ids.indexOf(selected);
        const next = ids[Math.max(0, Math.min(ids.length - 1, index + step))];
        if (next) {
          select(next);
          requestAnimationFrame(focusSelected);
        }
      } else if (
        match("enter") &&
        selected &&
        // The row itself, not the rename field that replaces its contents.
        (!control || target?.closest("button.task-card"))
      ) {
        event.preventDefault();
        event.stopPropagation();
        focusActiveTab();
      }
    };
    document.addEventListener("keydown", keydown, true);
    return () => document.removeEventListener("keydown", keydown, true);
  }, [shortcuts, enabled, mode, ids.join("\n"), selected]);
}
