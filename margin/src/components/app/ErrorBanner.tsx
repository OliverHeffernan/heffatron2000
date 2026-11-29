import { CircleAlert, X } from "lucide-react";

interface ErrorBannerProps {
  error: string;
  reconnect: () => void;
  dismiss: () => void;
}

/** An app-level failure, such as losing the backend, with a way to load everything again. */
export function ErrorBanner({ error, reconnect, dismiss }: ErrorBannerProps) {
  return (
    <div className="banner error" role="alert">
      <CircleAlert size={16} />
      <span>{error}</span>
      <button onClick={reconnect}>Reconnect</button>
      <button className="icon" aria-label="Dismiss error" onClick={dismiss}>
        <X size={14} />
      </button>
    </div>
  );
}
