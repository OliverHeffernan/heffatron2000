import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { desktop } from "./api";

/** A preference every device shares, such as recent palette items, or this device's own,
 *  such as the sidebar's width. */
export interface Preference<T> {
  key: string;
  shared: boolean;
  fallback: T;
  /** The localStorage key this preference was kept under before the daemon kept it. */
  legacy?: { key: string; read: (raw: string) => T | undefined };
}

interface Preferences {
  shared: Record<string, unknown>;
  device: Record<string, unknown>;
}

/** The daemon keeps preferences in the app; the browser demo keeps them in localStorage. */
let store: Preferences = { shared: {}, device: {} };
let ready = !desktop;
const defined: Preference<unknown>[] = [];
const listeners = new Set<() => void>();
const scope = (shared: boolean) => (shared ? store.shared : store.device);
const demoKey = (key: string, shared: boolean) => `ht2.pref.${shared ? "shared" : "device"}.${key}`;

function put(key: string, value: unknown, shared: boolean) {
  const next = { ...scope(shared) };
  if (value === undefined) delete next[key];
  else next[key] = value;
  store = shared ? { ...store, shared: next } : { ...store, device: next };
  listeners.forEach((listener) => listener());
}

function legacyValue<T>({ legacy }: Preference<T>): T | undefined {
  if (!legacy) return undefined;
  try {
    const raw = localStorage.getItem(legacy.key);
    return raw === null ? undefined : legacy.read(raw);
  } catch {
    return undefined;
  }
}

/** Declares a preference, so a value this device kept before the daemon kept it is
 *  brought across once the daemon's preferences load. */
export function preference<T>(declared: Preference<T>): Preference<T> {
  defined.push(declared as Preference<unknown>);
  return declared;
}

/** The preference's value: kept, else what this device saved before the daemon kept it,
 *  else its fallback. */
export function getPreference<T>(preference: Preference<T>): T {
  const kept = scope(preference.shared)[preference.key];
  if (kept !== undefined) return kept as T;
  if (desktop && ready) return preference.fallback;
  return legacyValue(preference) ?? preference.fallback;
}

/** Keeps the value, or forgets it when undefined, in the daemon on desktop, where every
 *  window and device that sees it follows the change. */
export function setPreference<T>(preference: Preference<T>, value: T | undefined) {
  const { key, shared, legacy } = preference;
  if (JSON.stringify(scope(shared)[key]) === JSON.stringify(value)) return;
  put(key, value, shared);
  if (!desktop) {
    try {
      if (value === undefined) localStorage.removeItem(demoKey(key, shared));
      else localStorage.setItem(demoKey(key, shared), JSON.stringify(value));
    } catch {
      /* The value still holds for this session. */
    }
    return;
  }
  void invoke("set_preference", { key, value, shared })
    .then(() => {
      if (legacy) localStorage.removeItem(legacy.key);
    })
    .catch(() => undefined);
}

if (desktop) {
  void listen<{ key: string; value?: unknown; shared: boolean }>("margin://preference", (event) => {
    const { key, value, shared } = event.payload;
    put(key, value ?? undefined, shared);
  });
  void invoke<Preferences>("preferences")
    .then((loaded) => {
      // Values set while loading are newer than the loaded ones.
      store = {
        shared: { ...loaded.shared, ...store.shared },
        device: { ...loaded.device, ...store.device },
      };
      ready = true;
      for (const item of defined) {
        const old = scope(item.shared)[item.key] === undefined ? legacyValue(item) : undefined;
        if (old !== undefined) setPreference(item, old);
        else if (item.legacy) localStorage.removeItem(item.legacy.key);
      }
    })
    .catch(() => undefined)
    .finally(() => {
      listeners.forEach((listener) => listener());
    });
} else {
  try {
    for (const shared of [true, false]) {
      const prefix = demoKey("", shared);
      for (let index = 0; index < localStorage.length; index++) {
        const name = localStorage.key(index);
        if (name?.startsWith(prefix)) {
          scope(shared)[name.slice(prefix.length)] = JSON.parse(localStorage.getItem(name) ?? "null");
        }
      }
    }
  } catch {
    /* The demo starts with fallbacks. */
  }
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The preference's value and a setter. */
export function usePreference<T>(preference: Preference<T>) {
  useSyncExternalStore(subscribe, () => store);
  return [getPreference(preference), (value: T) => setPreference(preference, value)] as const;
}
