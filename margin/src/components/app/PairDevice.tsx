import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { devicesApi, mobile } from "../../lib/api";
import "./PairDevice.css";

/** On a phone or tablet, asks for a pairing code until the device is in a group, then
 *  shows the app. Elsewhere it shows the app at once. */
export function PairGate({ children }: { children: ReactNode }) {
  const [paired, setPaired] = useState<boolean | null>(mobile ? null : true);
  useEffect(() => {
    if (!mobile) return;
    void devicesApi.list().then(
      (devices) => setPaired(devices.length > 0),
      () => setPaired(false),
    );
  }, []);
  if (paired === null) return null;
  if (paired) return <>{children}</>;
  return <PairDevice />;
}

const defaultName = /iPhone|iPod/.test(navigator.userAgent) ? "iPhone" : "iPad";

function PairDevice() {
  const [code, setCode] = useState("");
  const [name, setName] = useState(defaultName);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    devicesApi.pair(code.trim(), name).then(
      // Start over, connected, as a fresh launch of a paired device does.
      () => window.location.reload(),
      (failure) => {
        setError(String(failure));
        setBusy(false);
      },
    );
  };
  return (
    <main className="pair-device">
      <form onSubmit={submit}>
        <h1>Pair with your computers</h1>
        <p>
          Connect Tailscale on this device, then run <code>ht2 pair</code> on any computer in
          your group and enter the code it prints. Pairing with one computer reaches them all.
        </p>
        <label>
          Pairing code
          <textarea
            value={code}
            onChange={(event) => setCode(event.target.value)}
            placeholder="ht2-…"
            rows={4}
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
          />
        </label>
        <label>
          This device's name
          <input value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        {error && (
          <p className="pair-error" role="alert">
            {error}
          </p>
        )}
        <button className="primary" type="submit" disabled={busy || !code.trim().startsWith("ht2-")}>
          {busy ? "Pairing…" : "Pair"}
        </button>
      </form>
    </main>
  );
}
