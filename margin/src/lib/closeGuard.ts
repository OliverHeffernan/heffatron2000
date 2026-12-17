import { useSyncExternalStore } from "react";
import { findTab, panesOf, type Layout, type WidgetTab } from "./layout";
import { terminalTabs } from "./terminalTabs";
import type { Task } from "./types";

const turns: Partial<Record<Task["status"], string>> = {
  running: "is working",
  needsApproval: "is waiting for approval",
  asking: "is waiting for your answer",
};

/** A tab that closing would interrupt, and how, such as "vim is running in a terminal". */
export interface Busy {
  kind: "terminal" | "chat";
  text: string;
}

/** What closing `tab` would interrupt: a program in front of a terminal's shell, or a
 *  chat's active turn. Null when nothing would. */
export function busyReason(tab: WidgetTab, tasks: Task[]): Busy | null {
  if (tab.widget === "terminal") {
    const program = terminalTabs.running(tab.id);
    return program ? { kind: "terminal", text: `${program} is running in a terminal` } : null;
  }
  if (tab.widget !== "chat") return null;
  const task = tasks.find((item) => item.id === tab.taskId);
  const turn = task && turns[task.status];
  return turn ? { kind: "chat", text: `"${task.title}" ${turn}` } : null;
}

/** What closing these tabs, or every tab of `layout`, would interrupt. */
export function busyReasons(tabs: WidgetTab[] | Layout, tasks: Task[]): Busy[] {
  const list = Array.isArray(tabs) ? tabs : panesOf(tabs).flatMap((pane) => pane.tabs);
  return list.map((tab) => busyReason(tab, tasks)).filter((busy): busy is Busy => !!busy);
}

/** The tabs of `layout` with these IDs, in order. */
export const tabsOf = (layout: Layout, ids: string[]) =>
  ids.map((id) => findTab(layout, id)?.item).filter((tab): tab is WidgetTab => !!tab);

/** A close the user is asked to confirm. */
export interface CloseRequest {
  /** What is closing: "tab", "tabs" or "workspace". */
  what: "tab" | "tabs" | "workspace";
  reasons: Busy[];
}

let pending: (CloseRequest & { resolve: (ok: boolean) => void }) | null = null;
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((listener) => listener());

/** Resolves true at once when nothing is busy, else once the user answers the close
 *  dialog. A newer request cancels an unanswered one. */
export function confirmClose(what: CloseRequest["what"], reasons: Busy[]): Promise<boolean> {
  if (!reasons.length) return Promise.resolve(true);
  pending?.resolve(false);
  return new Promise((resolve) => {
    pending = { what, reasons, resolve };
    notify();
  });
}

/** Answers the close dialog. */
export function answerClose(ok: boolean) {
  const answered = pending;
  pending = null;
  notify();
  answered?.resolve(ok);
}

/** The close waiting for the user's answer, if any. */
export function useCloseRequest(): CloseRequest | null {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => pending,
  );
}

/** Whether the close dialog is open. */
export const closePending = () => pending !== null;
