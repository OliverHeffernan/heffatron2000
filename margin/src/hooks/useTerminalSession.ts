import { useEffect, useRef, useState, type RefObject } from "react";
import { registerTerminalInput } from "../lib/keymap";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { useConfig } from "../components/ConfigProvider";
import { api, desktop } from "../lib/api";
import { openLink } from "../lib/browser";
import type { FileReference } from "../lib/fileReferences";
import { errorText } from "../lib/format";
import type { TerminalEvent, TerminalRoot } from "../lib/types";

/** Loads the bundled icon fallback, which xterm needs before it measures its cells. */
async function loadIconFont() {
  const fonts = await document.fonts.load('12px "Margin Nerd Symbols"', "\ue0b0\uf120\u{f0001}");
  if (!fonts.length) throw new Error("Terminal icon font could not be loaded.");
}

/** The terminal's font: the stylesheet's terminal stack, with heffatron.fonts.terminal in
 *  front once ConfigProvider applies it, at the size of chat paragraph text (the root's
 *  13px × font scale). */
function terminalFont() {
  const root = getComputedStyle(document.documentElement);
  return {
    fontFamily: root.getPropertyValue("--terminal-mono").trim() || "monospace",
    fontSize: parseFloat(root.fontSize) || 13,
  };
}

function exitStatus(program: string, exitCode: number | null) {
  return exitCode === null ? `${program} exited` : `${program} exited · code ${exitCode}`;
}

export interface TerminalCallbacks {
  /** After output or input, and with `closing` once more before the terminal is disposed. */
  onActivity?: (terminal: Terminal, closing?: boolean) => void;
  /** The session's ID once it opens, and null when it closes. */
  onSession?: (session: string | null) => void;
  /** The shell or editor exited. */
  onExit?: () => void;
  /** Output from the program, as it is drawn. */
  onOutput?: () => void;
  /** Keys typed or text pasted into the terminal. */
  onInput?: () => void;
  /** A program asked for attention: a bell, or a desktop notification (OSC 9 or 777). */
  onAttention?: () => void;
  /** The shell reported a command's exit code, through OSC 133;D. */
  onCommandEnd?: (exitCode: number) => void;
  /** The tab showing the terminal, so app actions can type into it. */
  tabId?: string;
  /** Whether the terminal takes keyboard focus when it opens on screen; by default it does. */
  takesFocus?: () => boolean;
}

/** A native terminal drawn into `host`: Neovim on `file` when given, else a shell in
 *  `root`. Returns the opening or exit status and any error. */
export function useTerminalSession(
  host: RefObject<HTMLDivElement | null>,
  root: TerminalRoot,
  file?: FileReference,
  callbacks: TerminalCallbacks = {},
) {
  const { onActivity, onSession } = callbacks;
  const exit = useRef(callbacks.onExit);
  exit.current = callbacks.onExit;

  const rootKey = "taskId" in root ? `task:${root.taskId}` : `folder:${root.folder}`;
  const sessionChange = useRef(onSession);
  sessionChange.current = onSession;
  const terminalRef = useRef<Terminal | null>(null);
  const activity = useRef(onActivity);
  activity.current = onActivity;
  const signals = useRef(callbacks);
  signals.current = callbacks;
  const { theme, config } = useConfig();
  const palette = useRef(theme.terminal);
  palette.current = theme.terminal;
  useEffect(() => {
    if (terminalRef.current) terminalRef.current.options.theme = theme.terminal;
  }, [theme.terminal]);
  // Fits the open terminal to its pane again and tells the shell its new size.
  const refit = useRef(() => {});
  // ConfigProvider has updated the root's font variables before this runs.
  const fontScale = config?.fontScale;
  const terminalFontName = config?.fonts?.terminal;
  useEffect(() => {
    const terminal = terminalRef.current;
    if (!terminal) return;
    const { fontFamily, fontSize } = terminalFont();
    if (terminal.options.fontFamily === fontFamily && terminal.options.fontSize === fontSize) return;
    terminal.options.fontFamily = fontFamily;
    terminal.options.fontSize = fontSize;
    refit.current();
  }, [fontScale, terminalFontName]);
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
    /** Output the attached screen already shows ends here. */
    let shown = 0;
    let unsubscribe: (() => void) | undefined;
    let observer: ResizeObserver | undefined;
    let frame = 0;
    let exited = false;
    const early: TerminalEvent[] = [];
    const terminal = new Terminal({
      cursorBlink: true,
      ...terminalFont(),
      lineHeight: 1,
      // Drawn box, block and powerline glyphs fill their cells, so rows meet without gaps.
      customGlyphs: true,
      theme: palette.current,
      scrollback: 5000,
      // Hyperlinks programs print (OSC 8) open like any other link.
      linkHandler: { activate: (event, text) => openLink(text, event), allowNonHttpProtocols: false },
    });
    // Plain web addresses in the output are links too.
    terminal.registerLinkProvider({
      provideLinks(row, callback) {
        const line = terminal.buffer.active.getLine(row - 1)?.translateToString(true) ?? "";
        const links = [...line.matchAll(/https?:\/\/[^\s"'<>`]+[^\s"'<>`.,;:!?)\]}]/g)].map(
          (match) => ({
            text: match[0],
            range: {
              start: { x: match.index! + 1, y: row },
              end: { x: match.index! + match[0].length, y: row },
            },
            activate: (event: MouseEvent, text: string) => openLink(text, event),
          }),
        );
        callback(links.length ? links : undefined);
      },
    });
    terminalRef.current = terminal;
    terminal.onBell(() => signals.current.onAttention?.());
    const notify = () => {
      signals.current.onAttention?.();
      return true;
    };
    terminal.parser.registerOscHandler(9, notify);
    terminal.parser.registerOscHandler(777, notify);
    terminal.parser.registerOscHandler(133, (data) => {
      const [mark, code] = data.split(";");
      if (mark === "D" && code !== undefined && /^\d+$/.test(code)) {
        signals.current.onCommandEnd?.(Number(code));
      }
      // Not consumed, in case anything else reads shell marks.
      return false;
    });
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
      const skip = Math.max(0, shown - (event.offset ?? 0));
      if (event.data.length > skip) {
        terminal.write(new Uint8Array(event.data.slice(skip)), () => {
          signals.current.onOutput?.();
          activity.current?.(terminal);
        });
      }
      if (event.exited) {
        exited = true;
        activity.current?.(terminal);
        setStatus(exitStatus(path ? "Neovim" : "Shell", event.exitCode));
        exit.current?.();
      }
    };
    // Keys a chord held back, and then let go, are typed here as if typed directly.
    const unregister = registerTerminalInput(element, (data) => terminal.input(data, true));
    const input = terminal.onData((data) => {
      if (session && !exited) void api.writeTerminal(session, data).catch(failure);
      signals.current.onInput?.();
      activity.current?.(terminal);
    });
    // Fitted once the size stops changing, not on every frame of a divider drag or a pane
    // animation: each resize makes the shell redraw its prompt, and redraws at many
    // passing widths leave copies of the prompt stacked in the scrollback.
    let settle: number | undefined;
    let sent = "";
    const fitNow = () => {
      if (!alive || !visible()) return;
      fit.fit();
      if (!session || exited) return;
      const size = `${terminal.cols}x${terminal.rows}`;
      if (size === sent) return;
      sent = size;
      void api.resizeTerminal(session, terminal.cols, terminal.rows).catch(failure);
    };
    const resize = () => {
      cancelAnimationFrame(frame);
      window.clearTimeout(settle);
      settle = window.setTimeout(() => {
        frame = requestAnimationFrame(fitNow);
      }, 150);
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
      sent = `${terminal.cols}x${terminal.rows}`;
      const tab = signals.current.tabId;
      // A tab's shell may already run, opened by an earlier window or an app action.
      const id = await api.openTerminal(root, terminal.cols, terminal.rows, target, tab);
      const screen = await api.attachTerminal(id, terminal.cols, terminal.rows).catch(() => null);
      if (!alive) {
        await (tab ? api.detachTerminal(id) : api.closeTerminal(id));
        return;
      }
      if (screen) {
        shown = screen.offset;
        terminal.write(new Uint8Array(screen.data));
      }
      session = id;
      sessionChange.current?.(id);
      setStatus("");
      early.splice(0).forEach(receive);
      if ((signals.current.takesFocus?.() ?? true) && visible()) terminal.focus();
      observer = new ResizeObserver(resize);
      observer.observe(element);
      refit.current = fitNow;
    };
    open().catch((reason) => {
      if (alive) setStatus("");
      failure(reason);
    });
    return () => {
      alive = false;
      refit.current = () => {};
      cancelAnimationFrame(frame);
      window.clearTimeout(settle);
      observer?.disconnect();
      input.dispose();
      unregister();
      unsubscribe?.();
      // A tab's shell keeps running until the tab closes, for the next window to show;
      // the daemon closes it then. Others close with their view. The host also reaps
      // exited sessions, so a failed close needs no handling.
      if (session && signals.current.tabId) void api.detachTerminal(session).catch(() => undefined);
      else if (session) void api.closeTerminal(session).catch(() => undefined);
      if (session) sessionChange.current?.(null);
      terminalRef.current = null;
      if (session) activity.current?.(terminal, true);
      terminal.dispose();
    };
  }, [rootKey, path, line]);
  return { status, error };
}
