import { useEffect, useRef, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "./api";
import { demoThreadInfo } from "./demo";

/** A thread folder's Git state and pull request, from the `thread_info` command. */
export interface ThreadInfo {
  /** The branch, or the short SHA when detached; null outside a Git repository. */
  branch: string | null;
  detached: boolean;
  /** The ref the work is compared with, such as "origin/main". */
  base: string | null;
  ahead: number;
  filesChanged: number;
  added: number;
  removed: number;
  untracked: number;
  pr: { number: number; url: string; state: "open" | "draft" | "merged" | "closed" } | null;
}

interface Entry {
  info: ThreadInfo | null;
  /** When the last request for this folder started. */
  at: number;
  inflight: boolean;
  /** A pull request refresh was asked for while a request ran; it runs once that ends. */
  again: boolean | null;
  listeners: Set<() => void>;
}

/** One entry per folder and device, shared by every pane showing a thread in it. */
const entries = new Map<string, Entry>();
/** A folder on `device`, the key of the device whose daemon reads it. */
const keyOf = (path: string, device: string | undefined) => `${device ?? ""}\n${path}`;
/** Told whenever any folder's info arrives, for the state init.lua sees. */
const anyListeners = new Set<() => void>();
let version = 0;
function changed(current: Entry) {
  current.listeners.forEach((listener) => listener());
  version += 1;
  anyListeners.forEach((listener) => listener());
}

/** The info last fetched for a folder on `device`, without asking for it. */
export const knownThreadInfo = (path: string, device?: string) =>
  entries.get(keyOf(path, device))?.info ?? null;

/** Changes whenever any folder's info arrives. */
export function useThreadInfoVersion() {
  return useSyncExternalStore(
    (listener) => {
      anyListeners.add(listener);
      return () => anyListeners.delete(listener);
    },
    () => version,
  );
}
/** Folders waiting for a free slot, with their device and whether to look the pull
 *  request up again. */
const queue: [string, string | undefined, boolean][] = [];
/** At most this many folders run Git at once, however many panes are open. */
const slots = 2;
let running = 0;
/** A request sooner than this after the last one for the same folder reuses its result. */
const minGap = 4000;

function entry(path: string, device: string | undefined) {
  const key = keyOf(path, device);
  let found = entries.get(key);
  if (!found) {
    found = { info: null, at: 0, inflight: false, again: null, listeners: new Set() };
    entries.set(key, found);
  }
  return found;
}

function pump() {
  while (running < slots && queue.length) {
    const [path, device, refreshPr] = queue.shift()!;
    const current = entry(path, device);
    running += 1;
    current.at = Date.now();
    invoke<ThreadInfo>("thread_info", { path, refreshPr, device })
      .then((info) => {
        current.info = info;
        changed(current);
      })
      // The panel keeps what it showed; the next refresh tries again.
      .catch(() => {})
      .finally(() => {
        running -= 1;
        current.inflight = false;
        const again = current.again;
        current.again = null;
        if (again !== null) request(path, device, again, true);
        pump();
      });
  }
}

/** Asks for the info of a folder on `device`, unless one ran moments ago. `refreshPr`
 *  also skips the backend's minute-long pull request cache, as at the end of a turn. */
export function request(path: string, device: string | undefined, refreshPr = false, force = false) {
  if (!path) return;
  const current = entry(path, device);
  if (!desktop) {
    if (current.info) return;
    current.info = demoThreadInfo(path);
    changed(current);
    return;
  }
  if (current.inflight) {
    // Only a pull request refresh is worth repeating; the running request covers the rest.
    if (refreshPr) current.again = true;
    return;
  }
  if (!force && !refreshPr && Date.now() - current.at < minGap) return;
  current.inflight = true;
  queue.push([path, device, refreshPr]);
  pump();
}

/** How often a working thread's folder is checked again. */
const workingInterval = 15_000;

/** The latest info for `path` on `device`, refreshed on mount, every few seconds while
 *  `working`, when a turn ends, and when the window regains focus. */
export function useThreadInfo(path: string, working: boolean, device: string | undefined): ThreadInfo | null {
  const info = useSyncExternalStore(
    (listener) => {
      const current = entry(path, device);
      current.listeners.add(listener);
      return () => current.listeners.delete(listener);
    },
    () => entries.get(keyOf(path, device))?.info ?? null,
  );

  useEffect(() => {
    request(path, device);
    const focus = () => request(path, device);
    window.addEventListener("focus", focus);
    return () => window.removeEventListener("focus", focus);
  }, [path, device]);

  const wasWorking = useRef(working);
  useEffect(() => {
    if (wasWorking.current && !working) request(path, device, true);
    wasWorking.current = working;
    if (!working) return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") request(path, device);
    }, workingInterval);
    return () => window.clearInterval(timer);
  }, [path, device, working]);

  return info;
}
