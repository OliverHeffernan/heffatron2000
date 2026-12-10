import { leaf, readLayout, type Layout } from "./layout";

/** A workspace: a folder and its panes of terminal and chat tabs. New terminals start in
 *  the folder. Workspaces are the app's top level, like sessions in a terminal multiplexer. */
export interface Workspace {
  id: string;
  name: string;
  folder: string;
  layout: Layout;
  /** The thread whose app actions made the workspace; only that thread may close it. */
  openedBy?: string;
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
        name: typeof item.name === "string" && item.name.trim() ? item.name : folderName(item.folder),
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
