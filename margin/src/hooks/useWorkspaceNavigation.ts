import { enterWidget, useKeyActions } from "../lib/keymap";

interface WorkspaceNavigation {
  /** Off while loading or while a dialog is open. */
  enabled: boolean;
  /** False skips PANES mode: going down from a workspace goes into its focused widget. */
  panesMode: boolean;
  /** The workspaces' IDs, in sidebar order. */
  ids: string[];
  selected: string;
  select: (id: string) => void;
}

const dialogOpen = () => !!document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');
const focusSelected = () =>
  document.querySelector<HTMLElement>('.sidebar [aria-current="page"]')?.focus();
const activeTab = () =>
  document.querySelector<HTMLElement>('.workspace-view:not([hidden]) [role="tab"][tabindex="0"]');

/** WORKSPACES mode: next and previous workspace, and `enter` to go down into its panes. */
export function useWorkspaceNavigation(options: WorkspaceNavigation) {
  const { enabled, panesMode, ids, selected, select } = options;
  const live = (mode: string) => enabled && mode === "w" && !dialogOpen();
  const step = (by: number) => {
    const index = ids.indexOf(selected);
    const next = ids[Math.max(0, Math.min(ids.length - 1, index + by))];
    if (!next) return;
    select(next);
    requestAnimationFrame(focusSelected);
  };
  useKeyActions({
    next_workspace: ({ mode, target }) => live(mode) && !target?.closest("input, textarea, select") && (step(1), true),
    previous_workspace: ({ mode, target }) =>
      live(mode) && !target?.closest("input, textarea, select") && (step(-1), true),
    enter: ({ mode, target }) => {
      if (!live(mode) || !selected) return false;
      // The row itself, not the rename field that replaces its contents.
      const control = target?.closest('button, a, summary, input, select, textarea, [contenteditable="true"]');
      if (control && !target?.closest("button.task-card")) return false;
      const tab = activeTab();
      if (!tab) return false;
      if (panesMode || !enterWidget(tab.id.replace(/^tab-/, ""))) tab.focus();
      return true;
    },
  });
}
