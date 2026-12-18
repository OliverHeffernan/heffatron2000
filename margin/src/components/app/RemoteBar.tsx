import { useEffect, useState } from "react";
import { Monitor } from "lucide-react";
import { devicesApi } from "../../lib/api";
import { errorText } from "../../lib/format";
import { toast } from "./Toasts";
import "./RemoteBar.css";

/** Says which computer the window shows when it is not this one, with the way back. */
export function RemoteBar() {
  const [shown, setShown] = useState<{ name: string } | null>(null);
  useEffect(() => {
    void devicesApi.shown().then(setShown).catch(() => undefined);
  }, []);
  if (!shown) return null;
  return (
    <div className="remote-bar" role="status">
      <Monitor size={13} aria-hidden />
      <span>
        Showing <strong>{shown.name}</strong>. Its folders, pages and dialogs are on that computer.
      </span>
      <button
        type="button"
        onClick={() => void devicesApi.show(null).catch((failure) => toast(errorText(failure)))}
      >
        Back to this computer
      </button>
    </div>
  );
}
