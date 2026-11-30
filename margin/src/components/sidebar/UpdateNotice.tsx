import { useEffect, useState } from "react";
import { Download, LoaderCircle, X } from "lucide-react";
import { checkForUpdate, desktop, installUpdate, type AvailableUpdate } from "../../lib/api";
import "./UpdateNotice.css";

const every = 4 * 60 * 60 * 1000;

/** At the bottom of the sidebar when a newer release is published. */
export function UpdateNotice() {
  const [update, setUpdate] = useState<AvailableUpdate | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!desktop) return;
    // A failed check (offline, no release yet) stays quiet and is retried later.
    const check = () => void checkForUpdate().then(setUpdate, () => {});
    check();
    const timer = window.setInterval(check, every);
    return () => window.clearInterval(timer);
  }, []);
  if (!update || dismissed === update.version) return null;

  async function install() {
    setInstalling(true);
    setError(null);
    try {
      // Resolves only when the user keeps active turns; otherwise the app restarts.
      await installUpdate();
    } catch (cause) {
      setError(String(cause));
    }
    setInstalling(false);
  }
  return (
    <div className="update-notice" role="status">
      <div className="update-notice-title">
        <Download size={13} />
        <span>Update {update.version} available</span>
        <button
          className="update-notice-dismiss"
          aria-label="Hide until the next version"
          onClick={() => setDismissed(update.version)}
        >
          <X size={12} />
        </button>
      </div>
      {error && (
        <p className="update-notice-error" title={error}>
          Update failed: {error}
        </p>
      )}
      <button onClick={() => void install()} disabled={installing}>
        {installing ? <LoaderCircle className="spin" size={12} /> : null}
        {installing ? "Updating…" : "Restart to update"}
      </button>
    </div>
  );
}
