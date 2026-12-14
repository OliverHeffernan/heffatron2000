/** Notifications: cards stacked in a screen corner (heffatron.notifications), for things
 *  that need the user while the window that raised them is closed, such as Heff's
 *  approval requests. Any feature can post one; the same `id` replaces a card in place. */

export interface NotificationAction {
  label: string;
  primary?: boolean;
  /** Runs on click; the card is dismissed unless it returns false. */
  run: () => void | boolean | Promise<void | boolean>;
}
export interface AppNotification {
  id: string;
  title: string;
  /** A short description, such as the command an agent wants to run. */
  body?: string;
  /** Monospace detail, such as the command line. */
  detail?: string;
  tone?: "info" | "warning" | "error";
  actions?: NotificationAction[];
  /** Dismissed by itself after this many milliseconds; unset stays until acted on. */
  timeout?: number;
}

const MAX_BRIEF = 4;
type Listener = (items: AppNotification[]) => void;
let items: AppNotification[] = [];
const listeners = new Set<Listener>();
const timers = new Map<string, number>();
const publish = () => listeners.forEach((listener) => listener(items));

/** Posts a notification, or updates the one with the same id. Returns its id. */
export function notify(item: AppNotification): string {
  const known = items.some((other) => other.id === item.id);
  items = known ? items.map((other) => (other.id === item.id ? item : other)) : [...items, item];
  // Brief notices make way for newer ones; those waiting on the user stay.
  const brief = items.filter((other) => other.timeout);
  if (brief.length > MAX_BRIEF) {
    const dropped = new Set(brief.slice(0, brief.length - MAX_BRIEF).map((other) => other.id));
    dropped.forEach((id) => window.clearTimeout(timers.get(id)));
    items = items.filter((other) => !dropped.has(other.id));
  }
  window.clearTimeout(timers.get(item.id));
  if (item.timeout) timers.set(item.id, window.setTimeout(() => dismiss(item.id), item.timeout));
  publish();
  return item.id;
}
export function dismiss(id: string) {
  window.clearTimeout(timers.get(id));
  timers.delete(id);
  if (!items.some((item) => item.id === id)) return;
  items = items.filter((item) => item.id !== id);
  publish();
}
export function subscribeNotifications(listener: Listener) {
  listeners.add(listener);
  listener(items);
  return () => void listeners.delete(listener);
}
