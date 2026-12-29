import { useEffect, useRef, useState, type SetStateAction } from "react";
import { desktop, devicesApi, homeFolder, workspacesApi, type DeviceState, type DeviceWorkspaces } from "../lib/api";
import type { Layout } from "../lib/layout";
import {
  forgetSavedWorkspaces,
  loadWorkspaces,
  newWorkspace,
  saveWorkspaces,
  type Workspace,
  type Workspaces,
} from "../lib/workspaces";

/** One device's workspaces as this window last sent or heard them, each with `device` set;
 *  the daemon's version of them; whether an edit is on its way, whether another is waiting
 *  behind it, and the newest version heard about meanwhile. */
interface Synced {
  workspaces: Workspace[];
  /** The workspace this window shows on that device, kept when another device's is shown. */
  active: string;
  version: number;
  sending: boolean;
  queued: boolean;
  missed: { version: number; state: Workspaces } | null;
}

const withoutDevice = ({ device: _device, ...rest }: Workspace): Workspace => rest;

/** Every device's workspaces and the one on screen. Each device's daemon owns its own:
 *  an edit shows at once and is sent to the device it changed, and when another change
 *  reached that daemon first, its version replaces the edit. A device the window cannot
 *  reach keeps its workspaces out of the list until it can. The browser demo keeps them
 *  on this device. With none, the app starts with one in this computer's home folder. */
export function useWorkspaces() {
  const [state, setLocal] = useState<Workspaces>(() =>
    desktop ? { workspaces: [], active: "" } : loadWorkspaces(),
  );
  const [ready, setReady] = useState(!desktop);
  const [devices, setDevices] = useState<DeviceState[]>([]);
  const current = useRef(state);
  const synced = useRef(new Map<string, Synced>());
  /** This computer's key, from the first workspaces to arrive, which are its own. */
  const localKey = useRef<string | undefined>(undefined);
  const known = useRef<DeviceState[]>([]);
  const { workspaces } = state;
  const active = workspaces.some((item) => item.id === state.active)
    ? state.active
    : (workspaces[0]?.id ?? "");

  /** The devices whose workspaces show: this computer's, then every reachable one in the
   *  group's order. */
  function shownDevices() {
    const order = known.current.map((device) => device.key);
    const rank = (key: string) => (key === localKey.current ? -1 : order.indexOf(key) + 1 || order.length + 1);
    return [...synced.current.keys()]
      .filter(
        (key) => key === localKey.current || known.current.some((device) => device.key === key && device.connected),
      )
      .sort((a, b) => rank(a) - rank(b));
  }
  function publish(activeId = current.current.active) {
    const shown = shownDevices().flatMap((key) => synced.current.get(key)!.workspaces);
    // When the one on screen goes, such as with its device, the first takes its place for
    // good, so the device coming back does not pull the screen away from it.
    const settled = synced.current.has(localKey.current ?? "") && shown.length;
    const next = {
      workspaces: shown,
      active: settled && !shown.some((item) => item.id === activeId) ? shown[0].id : activeId,
    };
    current.current = next;
    setLocal(next);
  }
  function entry(key: string) {
    let found = synced.current.get(key);
    if (!found) {
      found = { workspaces: [], active: "", version: 0, sending: false, queued: false, missed: null };
      synced.current.set(key, found);
    }
    return found;
  }
  /** Shows `key`'s workspaces as its daemon has them. */
  function adopt(key: string, spaces: Workspaces) {
    const own = entry(key);
    own.workspaces = spaces.workspaces.map((item) => ({ ...item, device: key }));
    own.active = spaces.active;
    // The first time, the window shows what this computer showed last.
    publish(current.current.active || (key === localKey.current ? spaces.active : ""));
  }
  function send(key: string) {
    const status = entry(key);
    if (status.sending) {
      status.queued = true;
      return;
    }
    status.sending = true;
    status.missed = null;
    workspacesApi
      .set(key, status.version, { workspaces: status.workspaces.map(withoutDevice), active: status.active })
      .then((edit) => {
        status.version = edit.version;
        if (!edit.accepted && edit.state) {
          status.queued = false;
          adopt(key, edit.state);
        }
      })
      .catch(() => undefined)
      .finally(() => {
        status.sending = false;
        if (status.queued) {
          status.queued = false;
          send(key);
        } else if (status.missed && status.missed.version > status.version) {
          status.version = status.missed.version;
          adopt(key, status.missed.state);
        }
      });
  }
  /** Changes the list as the window shows it, then sends each device the part of it that
   *  changed there. */
  function setState(action: SetStateAction<Workspaces>) {
    const next = typeof action === "function" ? action(current.current) : action;
    if (next === current.current) return;
    current.current = next;
    setLocal(next);
    if (!desktop) return;
    for (const key of shownDevices()) {
      const own = entry(key);
      const mine = next.workspaces.filter((item) => item.device === key);
      const shownHere = mine.some((item) => item.id === next.active) ? next.active : own.active;
      const changed =
        shownHere !== own.active ||
        mine.length !== own.workspaces.length ||
        mine.some((item, index) => item !== own.workspaces[index]);
      own.workspaces = mine;
      own.active = shownHere;
      if (changed) send(key);
    }
  }

  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    const refreshDevices = () =>
      void devicesApi
        .list()
        .then((list) => {
          if (!alive) return;
          known.current = list;
          localKey.current ??= list.find((device) => device.this)?.key;
          setDevices(list);
          publish();
        })
        .catch(() => undefined);
    const stopDevices = devicesApi.follow(refreshDevices);
    refreshDevices();
    /** The first load failed, as it does on a phone that cannot reach a computer yet;
     *  the workspaces a daemon sends once it connects stand in for it. */
    let unloaded = false;
    const stop = workspacesApi.follow(({ device, version, state: spaces }: DeviceWorkspaces) => {
      const status = entry(device);
      if (status.sending) status.missed = { version, state: spaces };
      else if (version > status.version || !status.version) {
        status.version = version;
        adopt(device, spaces);
      }
      if (unloaded) setReady(true);
    });
    void workspacesApi.get().then((all) => {
      if (!alive) return;
      localKey.current = all[0]?.device ?? localKey.current;
      for (const { device, version, state: spaces } of all) {
        const status = entry(device);
        status.version = Math.max(status.version, version);
        adopt(device, spaces);
      }
      // Before the daemon kept workspaces, each device saved its own; the first window
      // to connect brings them along once, to this computer's daemon.
      const local = all[0];
      const saved = local && local.version === 0 ? loadWorkspaces() : null;
      if (local && saved?.workspaces.length) {
        setState((now) => ({
          workspaces: [
            ...saved.workspaces.map((item) => ({ ...item, device: local.device })),
            ...now.workspaces.filter((item) => item.device !== local.device),
          ],
          active: saved.active,
        }));
        forgetSavedWorkspaces();
      }
      setReady(true);
    }, () => {
      unloaded = true;
    });
    return () => {
      alive = false;
      void stop.then((unlisten) => unlisten());
      void stopDevices.then((unlisten) => unlisten());
    };
  }, []);
  useEffect(() => {
    if (!desktop) saveWorkspaces({ workspaces, active });
  }, [workspaces, active]);
  useEffect(() => {
    if (!ready || workspaces.length) return;
    let alive = true;
    const home = homeFolder();
    void home.then((folder) => {
      if (!alive) return;
      setState((now) => {
        if (now.workspaces.length) return now;
        const first = { ...newWorkspace(folder), device: localKey.current };
        return { workspaces: [first], active: first.id };
      });
    });
    return () => {
      alive = false;
    };
  }, [ready, workspaces.length]);

  const change = (id: string, action: (item: Workspace) => Workspace) =>
    setState((now) => ({
      ...now,
      workspaces: now.workspaces.map((item) => (item.id === id ? action(item) : item)),
    }));

  return {
    workspaces,
    active,
    /** Whether the workspaces have arrived from this computer's daemon. */
    ready,
    /** Every daemon in the group, this computer's first; empty in the browser demo. */
    devices,
    select: (id: string) =>
      setState((now) => (now.active === id ? now : { ...now, active: id })),
    /** A new workspace for `folder` on `device`, else this computer, shown unless
     *  `select` is false. */
    create(folder: string, select = true, device?: string) {
      const key = device ?? localKey.current;
      if (desktop && key !== localKey.current && !shownDevices().includes(key ?? "")) {
        throw new Error("That device is not connected, so it cannot open a workspace now.");
      }
      const added = { ...newWorkspace(folder), device: key };
      setState((now) => ({
        workspaces: [...now.workspaces, added],
        active: select ? added.id : now.active,
      }));
      return added;
    },
    rename: (id: string, name: string) => change(id, (item) => ({ ...item, name })),
    /** Moves a workspace to the folder its terminals are now in. Unchanged, nothing is saved. */
    setFolder: (id: string, folder: string) =>
      setState((now) =>
        now.workspaces.some((item) => item.id === id && item.folder !== folder)
          ? {
              ...now,
              workspaces: now.workspaces.map((item) => (item.id === id ? { ...item, folder } : item)),
            }
          : now,
      ),
    /** Removes a workspace. Its terminals close; its chats stay in `ht2 ls`. */
    close(id: string) {
      setState((now) => {
        const index = now.workspaces.findIndex((item) => item.id === id);
        const rest = now.workspaces.filter((item) => item.id !== id);
        const next = now.active === id ? (rest[Math.min(index, rest.length - 1)]?.id ?? "") : now.active;
        return { workspaces: rest, active: next };
      });
    },
    setLayout: (id: string, action: SetStateAction<Layout>) =>
      change(id, (item) => ({
        ...item,
        layout: typeof action === "function" ? action(item.layout) : action,
      })),
  };
}
