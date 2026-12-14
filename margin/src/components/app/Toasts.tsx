import { useEffect, useState } from "react";
import { CircleAlert, CircleCheck, X } from "lucide-react";
import "./Toasts.css";

interface Toast {
  id: number;
  text: string;
  kind: "error" | "info";
}

const events = new EventTarget();
let next = 0;

/** Shows a short message in the corner of the window: errors stay until dismissed or for
 *  ten seconds, anything else for four. */
export function toast(text: string, kind: Toast["kind"] = "info") {
  events.dispatchEvent(new CustomEvent<Toast>("toast", { detail: { id: ++next, text, kind } }));
}

export function Toasts() {
  const [toasts, setToasts] = useState<(Toast & { leaving?: boolean })[]>([]);
  useEffect(() => {
    const timers = new Set<number>();
    const dismiss = (id: number) => {
      setToasts((current) => current.map((item) => (item.id === id ? { ...item, leaving: true } : item)));
      timers.add(window.setTimeout(() => setToasts((current) => current.filter((item) => item.id !== id)), 180));
    };
    const show = (event: Event) => {
      const item = (event as CustomEvent<Toast>).detail;
      setToasts((current) => [...current.slice(-3), item]);
      timers.add(window.setTimeout(() => dismiss(item.id), item.kind === "error" ? 10_000 : 4_000));
    };
    const close = (event: Event) => dismiss((event as CustomEvent<number>).detail);
    events.addEventListener("toast", show);
    events.addEventListener("dismiss", close);
    return () => {
      events.removeEventListener("toast", show);
      events.removeEventListener("dismiss", close);
      timers.forEach((timer) => window.clearTimeout(timer));
    };
  }, []);
  if (!toasts.length) return null;
  return (
    <div className="toasts" role="status" aria-live="polite">
      {toasts.map((item) => (
        <div key={item.id} className={`toast toast-${item.kind}${item.leaving ? " toast-leaving" : ""}`}>
          {item.kind === "error" ? (
            <CircleAlert size={15} aria-hidden="true" />
          ) : (
            <CircleCheck size={15} aria-hidden="true" />
          )}
          <span className="toast-text">{item.text}</span>
          <button
            type="button"
            className="icon toast-close"
            aria-label="Dismiss"
            onClick={() => events.dispatchEvent(new CustomEvent("dismiss", { detail: item.id }))}
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>
      ))}
    </div>
  );
}
