import { useEffect, useRef, useState, type RefObject } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { useTheme } from "../components/ConfigProvider";
import { api, desktop } from "../lib/api";
import type { FileReference } from "../lib/fileReferences";
import { errorText } from "../lib/format";
import type { TerminalEvent } from "../lib/types";

/** Loads the bundled icon fallback, which xterm needs before it measures its cells. */
async function loadIconFont() {
  const fonts = await document.fonts.load('12px "Margin Nerd Symbols"', "\ue0b0\uf120\u{f0001}");
  if (!fonts.length) throw new Error("Terminal icon font could not be loaded.");
}

function exitStatus(program: string, exitCode: number | null) {
  return exitCode === null ? `${program} exited` : `${program} exited · code ${exitCode}`;
}

/** A native terminal drawn into `host`: Neovim on `file` when given, else a shell in the
 *  thread's worktree. `onActivity` runs after output or input, and with `closing` once
 *  more before the terminal is disposed. Returns the opening or exit status and any error. */
export function useTerminalSession(
  host: RefObject<HTMLDivElement | null>,
  taskId: string,
  file?: FileReference,
  onActivity?: (terminal: Terminal, closing?: boolean) => void,
) {
  const terminalRef = useRef<Terminal | null>(null);
  const activity = useRef(onActivity);
  activity.current = onActivity;
  const { theme } = useTheme();
  const palette = useRef(theme.terminal);
  palette.current = theme.terminal;
  useEffect(() => {
    if (terminalRef.current) terminalRef.current.options.theme = theme.terminal;
  }, [theme.terminal]);
  const path = file?.path;
  const line = file?.line;
  const opening = path ? "Opening Neovim…" : "Opening local shell…";
  const [status, setStatus] = useState(opening);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!desktop || !host.current) return;
    const element = host.current;
    setStatus(opening);
    setError("");
    let alive = true;
    let session: string | undefined;
    let unsubscribe: (() => void) | undefined;
    let observer: ResizeObserver | undefined;
    let frame = 0;
    let exited = false;
    const early: TerminalEvent[] = [];
    const terminal = new Terminal({
      cursorBlink: true,
      fontSize: 12,
      // FiraCode Nerd Font is used when installed; the bundled symbols cover icons otherwise.
      fontFamily:
        '"FiraCode Nerd Font", "FiraCode Nerd Font Mono", "Fira Code", "JetBrains Mono Variable", "Margin Nerd Symbols", monospace',
      lineHeight: 1,
      // Drawn box, block and powerline glyphs fill their cells, so rows meet without gaps.
      customGlyphs: true,
      theme: palette.current,
      scrollback: 5000,
    });
    terminalRef.current = terminal;
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    const visible = () => element.clientWidth > 0 && element.clientHeight > 0;
    const failure = (reason: unknown) => {
      if (alive) setError(errorText(reason));
    };
    const receive = (event: TerminalEvent) => {
      if (!alive) return;
      if (!session) {
        early.push(event);
        return;
      }
      if (event.sessionId !== session) return;
      if (event.data.length) {
        terminal.write(new Uint8Array(event.data), () => activity.current?.(terminal));
      }
      if (event.exited) {
        exited = true;
        activity.current?.(terminal);
        setStatus(exitStatus(path ? "Neovim" : "Shell", event.exitCode));
      }
    };
    const input = terminal.onData((data) => {
      if (session && !exited) void api.writeTerminal(session, data).catch(failure);
      activity.current?.(terminal);
    });
    const resize = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (!alive || !visible()) return;
        fit.fit();
        if (!session || exited) return;
        void api.resizeTerminal(session, terminal.cols, terminal.rows).catch(failure);
      });
    };
    const open = async () => {
      await loadIconFont();
      if (!alive) return;
      terminal.open(element);
      try {
        const webgl = new WebglAddon();
        // A lost context falls back to xterm's DOM renderer.
        webgl.onContextLoss(() => webgl.dispose());
        terminal.loadAddon(webgl);
      } catch {
        // No WebGL: keep the DOM renderer.
      }
      unsubscribe = await api.subscribeTerminal(receive);
      if (!alive) {
        unsubscribe();
        return;
      }
      fit.fit();
      const target = path ? { path, line } : undefined;
      const id = await api.openTerminal(taskId, terminal.cols, terminal.rows, target);
      if (!alive) {
        await api.closeTerminal(id);
        return;
      }
      session = id;
      setStatus("");
      early.splice(0).forEach(receive);
      if (visible()) terminal.focus();
      observer = new ResizeObserver(resize);
      observer.observe(element);
    };
    open().catch((reason) => {
      if (alive) setStatus("");
      failure(reason);
    });
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      observer?.disconnect();
      input.dispose();
      unsubscribe?.();
      // The host also reaps exited sessions, so a failed close needs no handling.
      if (session) void api.closeTerminal(session).catch(() => undefined);
      terminalRef.current = null;
      if (session) activity.current?.(terminal, true);
      terminal.dispose();
    };
  }, [taskId, path, line]);
  return { status, error };
}
