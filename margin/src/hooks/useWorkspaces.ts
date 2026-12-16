import { useEffect, useState, type SetStateAction } from "react";
import { homeDir } from "@tauri-apps/api/path";
import { desktop } from "../lib/api";
import type { Layout } from "../lib/layout";
import {
  loadWorkspaces,
  newWorkspace,
  saveWorkspaces,
  type Workspace,
  type Workspaces,
} from "../lib/workspaces";

/** The workspaces and the one on screen, saved on this device. With none saved, the app
 *  starts with one in the home folder. */
export function useWorkspaces() {
  const [state, setState] = useState<Workspaces>(loadWorkspaces);
  const { workspaces } = state;
  const active = workspaces.some((item) => item.id === state.active)
    ? state.active
    : (workspaces[0]?.id ?? "");

  useEffect(() => saveWorkspaces({ workspaces, active }), [workspaces, active]);
  useEffect(() => {
    if (workspaces.length) return;
    let alive = true;
    const home = desktop ? homeDir() : Promise.resolve("~");
    void home.then((folder) => {
      if (!alive) return;
      setState((current) => {
        if (current.workspaces.length) return current;
        const first = newWorkspace(folder);
        return { workspaces: [first], active: first.id };
      });
    });
    return () => {
      alive = false;
    };
  }, [workspaces.length]);

  const change = (id: string, action: (item: Workspace) => Workspace) =>
    setState((current) => ({
      ...current,
      workspaces: current.workspaces.map((item) => (item.id === id ? action(item) : item)),
    }));

  return {
    workspaces,
    active,
    select: (id: string) => setState((current) => ({ ...current, active: id })),
    /** Adds a workspace and shows it. */
    /** A new workspace for `folder`, shown unless `select` is false. */
    create(folder: string, select = true) {
      const added = newWorkspace(folder);
      setState((current) => ({
        workspaces: [...current.workspaces, added],
        active: select ? added.id : current.active,
      }));
      return added;
    },
    rename: (id: string, name: string) => change(id, (item) => ({ ...item, name })),
    /** Moves a workspace to the folder its terminals are now in. Unchanged, nothing is saved. */
    setFolder: (id: string, folder: string) =>
      setState((current) =>
        current.workspaces.some((item) => item.id === id && item.folder !== folder)
          ? {
              ...current,
              workspaces: current.workspaces.map((item) =>
                item.id === id ? { ...item, folder } : item,
              ),
            }
          : current,
      ),
    /** Removes a workspace. Its terminals close; its chats stay in `ht2 ls`. */
    close(id: string) {
      setState((current) => {
        const index = current.workspaces.findIndex((item) => item.id === id);
        const rest = current.workspaces.filter((item) => item.id !== id);
        const next =
          current.active === id
            ? (rest[Math.min(index, rest.length - 1)]?.id ?? "")
            : current.active;
        return { workspaces: rest, active: next };
      });
    },
    setLayout: (id: string, action: SetStateAction<Layout>) =>
      change(id, (item) => ({
        ...item,
        layout: typeof action === "function" ? action(item.layout) : action,
      })),
    /** Replaces the workspaces and the one on screen, as app actions an agent asked for do. */
    replace: (next: Workspaces) => setState(next),
    /** Changes every workspace's layout at once, for moves that span workspaces. */
    setAll: (action: (workspaces: Workspace[]) => Workspace[]) =>
      setState((current) => ({ ...current, workspaces: action(current.workspaces) })),
  };
}
