import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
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
  const nameNow = useRef(name);
  nameNow.current = name;
  const pair = (code: string) => {
    setBusy(true);
    setError(null);
    devicesApi.pair(code.trim(), nameNow.current).then(
      // Start over, connected, as a fresh launch of a paired device does.
      () => window.location.reload(),
      (failure) => {
        setError(String(failure));
        setBusy(false);
      },
    );
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    pair(code);
  };
  // Scanning ht2 pair's QR code with the camera opens the app with its link: pair at once.
  useEffect(() => {
    const take = () =>
      void invoke<string | null>("take_pair_link").then((linked) => {
        if (!linked) return;
        setCode(linked);
        pair(linked);
      });
    take();
    const stop = listen("margin://pair-link", take);
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  return (
    <main className="pair-device">
      <form onSubmit={submit}>
        <h1>Pair with your computers</h1>
        <p>
          Connect Tailscale on this device, then run <code>ht2 pair</code> on any computer in
          your group and scan its QR code with the camera, or paste the code it prints. Pairing
          with one computer reaches them all.
        </p>
        <label>
          Pairing code
          <textarea
            value={code}
            onChange={(event) => setCode(event.target.value)}
            placeholder="ht2-…"
            rows={4}
            autoFocus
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
