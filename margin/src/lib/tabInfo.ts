import { useSyncExternalStore } from "react";
import type { TabStatus } from "./tabStatus";

/** What a tab shows that only its workspace's view knows: its name, a terminal's
 *  foreground program and the status dot beside it. */
export interface TabInfo {
  title: string;
  program?: string;
  status?: TabStatus;
}

const byWorkspace = new Map<string, Record<string, TabInfo>>();
const listeners = new Set<() => void>();
let version = 0;

/** Every workspace view reports its tabs here, so init.lua sees them whatever is on screen. */
export function publishTabs(workspaceId: string, tabs: Record<string, TabInfo>) {
  const before = byWorkspace.get(workspaceId);
  if (before && JSON.stringify(before) === JSON.stringify(tabs)) return;
  byWorkspace.set(workspaceId, tabs);
  version += 1;
  listeners.forEach((listener) => listener());
}

export function forgetTabs(workspaceId: string) {
  if (!byWorkspace.delete(workspaceId)) return;
  version += 1;
  listeners.forEach((listener) => listener());
}

export const tabInfo = (workspaceId: string, tabId: string): TabInfo | undefined =>
  byWorkspace.get(workspaceId)?.[tabId];

/** Changes whenever a tab's reported info does. */
export function useTabInfoVersion() {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => version,
  );
}
