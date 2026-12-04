import { useEffect } from "react";
import { matchesShortcut, type ShortcutMap } from "../lib/shortcuts";
import type { Task } from "../lib/types";

interface ThreadNavigation {
  shortcuts?: ShortcutMap;
  /** Off while loading or while a dialog is open. */
  enabled: boolean;
  mode: string;
  threads: Task[];
  selected: string;
  select: (id: string) => void;
}

const focusSelectedThread = () =>
  document.querySelector<HTMLElement>(`[aria-current="page"]`)?.focus();
const focusActiveTab = () =>
  document
    .querySelector<HTMLElement>('.thread-workspace:not([hidden]) [role="tab"][tabindex="0"]')
    ?.focus();

/** THREADS mode: next and previous thread, and Enter to go down into the thread's panes. */
export function useThreadNavigation(options: ThreadNavigation) {
  const { shortcuts, enabled, mode, threads, selected, select } = options;
  useEffect(() => {
    if (!shortcuts || !enabled || mode !== "threads") return;
    const keydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || document.querySelector("dialog[open]")) {
        return;
      }
      const target = event.target instanceof Element ? event.target : null;
      const control = !!target?.closest(
        'button, a, summary, input, select, textarea, [contenteditable="true"]',
      );
      const match = (name: keyof ShortcutMap) => matchesShortcut(event, shortcuts[name]);
      const step = match("next_thread") ? 1 : match("previous_thread") ? -1 : 0;
      if (step && !target?.closest("input, textarea, select")) {
        event.preventDefault();
        event.stopPropagation();
        const index = threads.findIndex((item) => item.id === selected);
        const next = threads[Math.max(0, Math.min(threads.length - 1, index + step))];
        if (next) {
          select(next.id);
          requestAnimationFrame(focusSelectedThread);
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
  }, [shortcuts, enabled, mode, threads, selected]);
}
