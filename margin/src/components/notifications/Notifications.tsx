import { useEffect, useState } from "react";
import { Bell, ShieldAlert, TriangleAlert, X } from "lucide-react";
import {
  dismiss,
  subscribeNotifications,
  type AppNotification,
  type NotificationAction,
} from "../../lib/notifications";
import type { NotificationCorner } from "../../lib/themes";
import "./Notifications.css";

/** Every posted notification, stacked in `corner`, newest nearest the corner. */
export function Notifications({ corner }: { corner: NotificationCorner }) {
  const [items, setItems] = useState<AppNotification[]>([]);
  useEffect(() => subscribeNotifications(setItems), []);
  const top = corner.startsWith("top");
  // Newest nearest the corner: at the top of a top stack, at the bottom of a bottom one.
  const ordered = top ? [...items].reverse() : items;
  return (
    <section
      className={`notification-stack ${corner}`}
      aria-label="Notifications"
      aria-live="polite"
    >
      {ordered.map((item) => (
        <NotificationCard key={item.id} item={item} />
      ))}
    </section>
  );
}

function NotificationCard({ item }: { item: AppNotification }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const Icon = item.tone === "warning" ? ShieldAlert : item.tone === "error" ? TriangleAlert : Bell;
  async function act(action: NotificationAction) {
    setBusy(true);
    setError(null);
    try {
      const keep = (await action.run()) === false;
      if (!keep) dismiss(item.id);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  }
  return (
    <article className={`notification ${item.tone ?? "info"}`} role="status">
      <header>
        <Icon size={15} aria-hidden="true" />
        <h3>{item.title}</h3>
        <button
          type="button"
          className="icon notification-close"
          aria-label="Dismiss"
          onClick={() => dismiss(item.id)}
        >
          <X size={13} aria-hidden="true" />
        </button>
      </header>
      {item.body && <p>{item.body}</p>}
      {item.detail && <pre>{item.detail}</pre>}
      {error && <p className="notification-error">{error}</p>}
      {!!item.actions?.length && (
        <div className="notification-actions">
          {item.actions.map((action) => (
            <button
              key={action.label}
              type="button"
              className={action.primary ? "primary" : undefined}
              disabled={busy}
              onClick={() => void act(action)}
            >
              {action.label}
            </button>
          ))}
        </div>
      )}
    </article>
  );
}
