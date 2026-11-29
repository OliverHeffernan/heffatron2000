import { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { api, desktop } from "../lib/api";
import type { FileReference } from "../lib/fileReferences";
import type { TerminalEvent } from "../lib/types";
import { useTheme } from "./ThemeSettings";
import "@xterm/xterm/css/xterm.css";
import "./TerminalPane.css";

export default function TerminalPane({ taskId, file }: { taskId: string; file?: FileReference }) {
  const host = useRef<HTMLDivElement>(null);
  const terminalRef = useRef<Terminal | null>(null);
  const { theme } = useTheme();
  const palette = useRef(theme.terminal);
  palette.current = theme.terminal;
  useEffect(() => {
    if (terminalRef.current) terminalRef.current.options.theme = theme.terminal;
  }, [theme.terminal]);
  const [status, setStatus] = useState(file ? "Opening Neovim…" : "Opening local shell…");
  const [error, setError] = useState("");
  const path = file?.path;
  const line = file?.line;
  useEffect(() => {
    if (!desktop || !host.current) return;
    setStatus(path ? "Opening Neovim…" : "Opening local shell…");
    setError("");
    let alive = true;
    let session: string | undefined;
    let unsubscribe: (() => void) | undefined;
    let observer: ResizeObserver | undefined;
    let frame = 0;
    let exited = false;
    const early: TerminalEvent[] = [];
    const terminal = new Terminal({ cursorBlink: true, fontSize: 12, fontFamily: '"IBM Plex Mono", "Margin Nerd Symbols", monospace', theme: palette.current, scrollback: 5000 });
    terminalRef.current = terminal;
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    const failure = (reason: unknown) => { if (alive) setError(reason instanceof Error ? reason.message : String(reason)); };
    const receive = (event: TerminalEvent) => {
      if (!alive) return;
      if (!session) { early.push(event); return; }
      if (event.sessionId !== session) return;
      if (event.data.length) terminal.write(new Uint8Array(event.data));
      if (event.exited) { exited = true; setStatus(`${path ? "Neovim" : "Shell"} exited${event.exitCode === null ? "" : ` · code ${event.exitCode}`}`); }
    };
    const input = terminal.onData(data => { if (session && !exited) void api.writeTerminal(session, data).catch(failure); });
    void (async () => {
      try {
        // Load the bundled icon fallback before xterm measures or fits its cells.
        const fonts = await document.fonts.load('12px "Margin Nerd Symbols"', "\ue0b0\uf120\u{f0001}");
        if (!alive) return;
        if (!fonts.length) throw new Error("Terminal icon font could not be loaded.");
        terminal.open(host.current!);
        unsubscribe = await api.subscribeTerminal(receive);
        if (!alive) { unsubscribe(); return; }
        fit.fit();
        const id = await api.openTerminal(taskId, terminal.cols, terminal.rows, path ? { path, line } : undefined);
        if (!alive) { await api.closeTerminal(id); return; }
        session = id;
        setStatus("");
        early.splice(0).forEach(receive);
        if (host.current?.clientWidth && host.current.clientHeight) terminal.focus();
        observer = new ResizeObserver(() => {
          cancelAnimationFrame(frame);
          frame = requestAnimationFrame(() => {
            if (!alive || !host.current?.clientWidth || !host.current.clientHeight) return;
            fit.fit();
            if (session && !exited) void api.resizeTerminal(session, terminal.cols, terminal.rows).catch(failure);
          });
        });
        observer.observe(host.current!);
      } catch (reason) { if (alive) setStatus(""); failure(reason); }
    })();
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      observer?.disconnect();
      input.dispose();
      unsubscribe?.();
      if (session) void api.closeTerminal(session).catch(() => { /* Host also reaps exited sessions. */ });
      terminalRef.current = null;
      terminal.dispose();
    };
  }, [taskId, path, line]);
  if (!desktop) return <div className="empty compact"><h2>{file ? "Neovim requires the desktop app" : "Native terminal unavailable"}</h2>{file && <p>{file.path}:{file.line ?? 1}</p>}<p>The browser demo has no shell or local filesystem access. Open heffatron2000’s desktop app to use a real terminal.</p><p>A native terminal runs outside the agent’s sandbox and can change files without agent approval.</p></div>;
  return <div className="terminal-pane">
    {status && <div className="terminal-notice" role="status">{status}</div>}
    {error && <div className="banner error" role="alert">{error}</div>}
    <div ref={host} className="terminal-host" aria-label={file ? `Neovim: ${file.path}:${file.line ?? 1}` : "Task terminal"} />
  </div>;
}
