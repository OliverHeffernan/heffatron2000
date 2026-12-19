import { needsYou, working } from "./format";
import { leaf, panesOf, readLayout, type Layout } from "./layout";
import type { Task } from "./types";

/** A workspace: a folder and its panes of terminal and chat tabs. New terminals start in
 *  the folder. Workspaces are the app's top level, like sessions in a terminal multiplexer. */
export interface Workspace {
  id: string;
  name: string;
  folder: string;
  layout: Layout;
  /** The thread whose app actions made the workspace; only that thread may close it. */
  openedBy?: string;
  /** The key of the device whose daemon keeps it, where its terminals, chats and files
   *  are. The window adds it; daemons never see it. Missing in the browser demo. */
  device?: string;
}
export interface Workspaces {
  workspaces: Workspace[];
  active: string;
}

const key = "ht2.workspaces";

/** The last folder name, as a workspace's default name. */
export const folderName = (folder: string) =>
  folder.split(/[\\/]/).filter(Boolean).at(-1) || folder || "Home";

/** A workspace with one terminal in its folder. */
export const newWorkspace = (folder: string): Workspace => ({
  id: crypto.randomUUID(),
  name: folderName(folder),
  folder,
  layout: leaf(),
});

/** Saved workspaces; a corrupt layout starts again with one terminal. */
export function loadWorkspaces(): Workspaces {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return { workspaces: [], active: "" };
    const saved = JSON.parse(raw) as { workspaces?: unknown; active?: unknown };
    const workspaces: Workspace[] = [];
    for (const value of Array.isArray(saved.workspaces) ? saved.workspaces : []) {
      const item = value as Record<string, unknown>;
      if (typeof item?.id !== "string" || typeof item.folder !== "string" || !item.folder) continue;
      const layout = readLayout(item.layout);
      workspaces.push({
        id: item.id,
        name:
          typeof item.name === "string" && item.name.trim() ? item.name : folderName(item.folder),
        folder: item.folder,
        layout: layout === undefined ? leaf() : layout,
        ...(typeof item.openedBy === "string" && item.openedBy ? { openedBy: item.openedBy } : {}),
      });
    }
    const active = typeof saved.active === "string" ? saved.active : "";
    return { workspaces, active };
  } catch {
    return { workspaces: [], active: "" };
  }
}

/** Forgets the workspaces this device saved before the daemon kept them. */
export function forgetSavedWorkspaces() {
  try {
    localStorage.removeItem(key);
  } catch {
    /* Nothing was saved. */
  }
}

export function saveWorkspaces(state: Workspaces) {
  try {
    localStorage.setItem(key, JSON.stringify(state));
  } catch {
    /* The workspaces still work for this session. */
  }
}

const inside = (folder: string, parent: string) => {
  const trim = (path: string) => path.replace(/[\\/]+$/, "");
  const child = trim(folder);
  const root = trim(parent);
  return child === root || child.startsWith(`${root}/`) || child.startsWith(`${root}\\`);
};

/** The workspace for a folder: the one whose folder holds it most closely. */
export function workspaceFor(workspaces: Workspace[], folder: string) {
  return workspaces
    .filter((item) => inside(folder, item.folder))
    .sort((a, b) => b.folder.length - a.folder.length)[0];
}

/** The workspace's chats plus every sub-thread whose root ancestor is one of them, each
 *  once. Sub-threads may run in their own worktree folders, so they go by ancestry instead. */
export function threadsOf(workspace: Workspace, tasks: Task[]) {
  const ids = new Set(
    panesOf(workspace.layout)
      .flatMap((pane) => pane.tabs)
      .filter((item) => item.widget === "chat")
      .map((item) => item.taskId),
  );
  const chats = tasks.filter((task) => ids.has(task.id));
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const roots = new Set(chats.map((task) => task.id));
  const found = new Map(chats.map((task) => [task.id, task]));
  for (const task of tasks) {
    if (!task.parentId || found.has(task.id)) continue;
    const seen = new Set<string>();
    let root: Task | undefined = task;
    while (root?.parentId && !seen.has(root.id)) {
      seen.add(root.id);
      root = byId.get(root.parentId);
    }
    if (root && roots.has(root.id)) found.set(task.id, task);
  }
  return [...found.values()];
}

/** The sidebar's two sections. Idle workspaces, with no working thread, form a queue:
 *  the one that stopped working longest ago is at the top and one that just finished joins
 *  the bottom, after those with no thread times. Working workspaces sit apart at the foot
 *  of the sidebar, the one that started first at the top. Ties keep the saved order. */
export function sidebarSections(workspaces: Workspace[], tasks: Task[]) {
  const keyed = workspaces.map((workspace, index) => {
    const threads = threadsOf(workspace, tasks);
    const busy = threads.filter(working);
    const times = (busy.length ? busy : threads)
      .map((task) => (task.statusSince ? Date.parse(task.statusSince) : NaN))
      .filter((time) => Number.isFinite(time));
    // Idle: when its last thread stopped. Working: when its first thread started.
    const at = times.length ? (busy.length ? Math.min(...times) : Math.max(...times)) : null;
    return { workspace, index, busy: busy.length > 0, at };
  });
  // Oldest first in both; workspaces without times count as oldest.
  const order = (items: typeof keyed) =>
    items
      .sort((a, b) => (a.at ?? -Infinity) - (b.at ?? -Infinity) || a.index - b.index)
      .map((item) => item.workspace);
  return {
    idle: order(keyed.filter((item) => !item.busy)),
    working: order(keyed.filter((item) => item.busy)),
  };
}

/** The sidebar's order from top to bottom, which next and previous workspace follow. */
export function sidebarOrder(workspaces: Workspace[], tasks: Task[]) {
  const { idle, working } = sidebarSections(workspaces, tasks);
  return [...idle, ...working];
}

/** A workspace's terminals and chats, and how many threads, sub-threads included, are
 *  working or need you. */
export function workspaceSummary(workspace: Workspace, tasks: Task[]) {
  const tabs = panesOf(workspace.layout).flatMap((pane) => pane.tabs);
  const chats = tabs
    .filter((item) => item.widget === "chat")
    .map((item) => tasks.find((task) => task.id === item.taskId))
    .filter((task): task is Task => Boolean(task));
  const terminals = tabs.filter((item) => item.widget === "terminal").length;
  const browsers = tabs.filter((item) => item.widget === "browser").length;
  const documents = tabs.filter((item) => item.widget === "markdown").length;
  const threads = threadsOf(workspace, tasks);
  const busy = threads.filter(working).length;
  const failed = threads.filter((task) => task.status === "error").length;
  const attention = threads.filter(needsYou).length - failed;
  const parts = [
    terminals && `${terminals} terminal${terminals === 1 ? "" : "s"}`,
    chats.length && `${chats.length} chat${chats.length === 1 ? "" : "s"}`,
    browsers && `${browsers} browser${browsers === 1 ? "" : "s"}`,
    documents && `${documents} document${documents === 1 ? "" : "s"}`,
  ].filter(Boolean);
  // A failed thread shows in red, apart from ones waiting on an answer or approval.
  const status = failed ? "error" : attention ? "needsApproval" : busy ? "running" : "idle";
  // The most urgent count is the label; the rest follow in the detail.
  const counts = [
    failed && `${failed} failed`,
    attention && `${attention} need${attention === 1 ? "s" : ""} you`,
    busy && `${busy} working`,
  ].filter(Boolean);
  return {
    status,
    label: counts[0] || parts.join(" · ") || "Empty",
    detail: counts.length ? [...counts.slice(1), ...parts].join(" · ") : "",
  };
}
