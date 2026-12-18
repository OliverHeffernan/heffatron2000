import { useEffect, useRef, useState, type SetStateAction } from "react";
import { homeDir } from "@tauri-apps/api/path";
import { desktop, workspacesApi } from "../lib/api";
import type { Layout } from "../lib/layout";
import {
  forgetSavedWorkspaces,
  loadWorkspaces,
  newWorkspace,
  saveWorkspaces,
  type Workspace,
  type Workspaces,
} from "../lib/workspaces";

/** The workspaces and the one on screen. The daemon owns them: an edit shows at once and
 *  is sent to it, and when another change reached it first, the daemon's version replaces
 *  the edit. The browser demo keeps them on this device. With none, the app starts with
 *  one in the home folder. */
export function useWorkspaces() {
  const [state, setLocal] = useState<Workspaces>(() =>
    desktop ? { workspaces: [], active: "" } : loadWorkspaces(),
  );
  const [ready, setReady] = useState(!desktop);
  const current = useRef(state);
  /** The daemon's version this window last saw, whether an edit is on its way, whether
   *  another is waiting behind it, and the newest version heard about meanwhile. */
  const sync = useRef<{ version: number; sending: boolean; queued: boolean; missed: { version: number; state: Workspaces } | null }>(
    { version: 0, sending: false, queued: false, missed: null },
  );
  const { workspaces } = state;
  const active = workspaces.some((item) => item.id === state.active)
    ? state.active
    : (workspaces[0]?.id ?? "");

  function adopt(next: Workspaces) {
    current.current = next;
    setLocal(next);
  }
  function send() {
    const status = sync.current;
    if (status.sending) {
      status.queued = true;
      return;
    }
    status.sending = true;
    status.missed = null;
    workspacesApi
      .set(status.version, current.current)
      .then((edit) => {
        status.version = edit.version;
        if (!edit.accepted && edit.state) {
          status.queued = false;
          adopt(edit.state);
        }
      })
      .catch(() => undefined)
      .finally(() => {
        status.sending = false;
        if (status.queued) {
          status.queued = false;
          send();
        } else if (status.missed && status.missed.version > status.version) {
          status.version = status.missed.version;
          adopt(status.missed.state);
        }
      });
  }
  function setState(action: SetStateAction<Workspaces>) {
    const next = typeof action === "function" ? action(current.current) : action;
    if (next === current.current) return;
    adopt(next);
    if (desktop) send();
  }

  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    const stop = workspacesApi.follow((spaces) => {
      const status = sync.current;
      if (status.sending) status.missed = spaces;
      else if (spaces.version > status.version) {
        status.version = spaces.version;
        adopt(spaces.state);
      }
    });
    void workspacesApi.get().then(async (spaces) => {
      if (!alive) return;
      sync.current.version = Math.max(sync.current.version, spaces.version);
      // Before the daemon kept workspaces, each device saved its own; the first window
      // to connect brings them along once.
      const saved = spaces.version === 0 ? loadWorkspaces() : null;
      if (saved?.workspaces.length) {
        setState(saved);
        forgetSavedWorkspaces();
      } else {
        adopt(spaces.state);
      }
      setReady(true);
    });
    return () => {
      alive = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  useEffect(() => {
    if (!desktop) saveWorkspaces({ workspaces, active });
  }, [workspaces, active]);
  useEffect(() => {
    if (!ready || workspaces.length) return;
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
  }, [ready, workspaces.length]);

  const change = (id: string, action: (item: Workspace) => Workspace) =>
    setState((current) => ({
      ...current,
      workspaces: current.workspaces.map((item) => (item.id === id ? action(item) : item)),
    }));

  return {
    workspaces,
    active,
    /** Whether the workspaces have arrived from the daemon. */
    ready,
    select: (id: string) =>
      setState((current) => (current.active === id ? current : { ...current, active: id })),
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
    /** Changes every workspace's layout at once, for moves that span workspaces. */
    setAll: (action: (workspaces: Workspace[]) => Workspace[]) =>
      setState((current) => ({ ...current, workspaces: action(current.workspaces) })),
  };
}
