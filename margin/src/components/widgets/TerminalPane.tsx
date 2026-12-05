import { useEffect, useRef, useState } from "react";
import { api, desktop } from "../../lib/api";
import { useTerminalSession } from "../../hooks/useTerminalSession";
import type { FileReference } from "../../lib/fileReferences";
import type { TabMark } from "../../lib/tabStatus";
import { terminalTabs } from "../../lib/terminalTabs";
import type { TerminalRoot } from "../../lib/types";
import { TerminalUnavailable } from "./TerminalUnavailable";
import "@xterm/xterm/css/xterm.css";
import "./TerminalPane.css";

interface TerminalPaneProps {
  tabId: string;
  root: TerminalRoot;
  /** Opens Neovim on this file instead of a shell. */
  file?: FileReference;
  /** The shell or editor exited, so its tab can close. */
  exited: () => void;
  /** Gets the name of the program in the foreground whenever it changes. */
  rename: (program: string) => void;
  /** Gets the shell's working directory whenever it moves, by cd, alias, pushd or any
   *  other means: it is read from the shell process itself. */
  moved: (cwd: string) => void;
  /** Whether a program is producing output by itself, rather than echoing typing. */
  working: (working: boolean) => void;
  /** Something to show on the tab until it is looked at. */
  mark: (mark: TabMark) => void;
}

/** Output this soon after typing is taken as an echo of it. */
const echo = 500;
/** Working stops this long after the last output. */
const quiet = 2000;

/** A native terminal tab: a shell in its workspace's folder, or Neovim on `file`. */
export default function TerminalPane(props: TerminalPaneProps) {
  const { tabId, file, exited } = props;
  const rename = useRef(props.rename);
  rename.current = props.rename;
  const moved = useRef(props.moved);
  moved.current = props.moved;
  /** The folder this tab last reported, starting where its shell started, so restored
   *  terminals reporting their first folder change nothing. */
  const lastCwd = useRef("folder" in props.root ? props.root.folder : undefined);
  const report = useRef(props);
  report.current = props;
  const timer = useRef<number | undefined>(undefined);
  const lastInput = useRef(0);
  const lastOutput = useRef(0);
  /** A program was in front of the shell, and whether it worked while there. */
  const command = useRef<{ worked: boolean } | null>(null);
  const exitCode = useRef<number | null>(null);
  const working = useRef(false);
  const quietTimer = useRef<number | undefined>(undefined);
  function setWorking(next: boolean) {
    if (working.current === next) return;
    working.current = next;
    report.current.working(next);
  }
  /** Asks which program is in front shortly after output or input: starting or quitting
   *  a program always redraws the screen. */
  function checkProgram() {
    if (timer.current !== undefined) return;
    timer.current = window.setTimeout(() => {
      timer.current = undefined;
      const id = session.current;
      if (!id) return;
      void api
        .terminalState(id)
        .then((state) => {
          if (state.program) rename.current(state.program);
          if (!file && state.cwd && state.cwd !== lastCwd.current) {
            lastCwd.current = state.cwd;
            moved.current(state.cwd);
          }
          const now = Date.now();
          if (state.busy) {
            command.current ??= { worked: false };
            exitCode.current = null;
            if (now - lastOutput.current < quiet) {
              command.current.worked = true;
              setWorking(true);
              window.clearTimeout(quietTimer.current);
              quietTimer.current = window.setTimeout(() => {
                setWorking(false);
                checkProgram();
              }, quiet);
            }
            return;
          }
          // Back at the shell: a command that worked has ended.
          const ended = command.current;
          command.current = null;
          setWorking(false);
          if (!ended?.worked) return;
          report.current.mark(exitCode.current ? "failed" : "done");
          exitCode.current = null;
        })
        .catch(() => undefined);
    }, 250);
  }
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      window.clearTimeout(quietTimer.current);
    },
    [],
  );
  // Where the shell started; it keeps running if the tab's saved folder changes.
  const [root] = useState(props.root);
  const host = useRef<HTMLDivElement>(null);
  const session = useRef<string | null>(null);
  const { status, error } = useTerminalSession(host, root, file, {
    onSession: (id) => {
      if (session.current) terminalTabs.remove(session.current);
      session.current = id;
      if (id) terminalTabs.set(id, tabId);
      if (id) checkProgram();
    },
    onActivity: (_, closing) => {
      if (!closing) checkProgram();
    },
    onExit: exited,
    onInput: () => {
      lastInput.current = Date.now();
    },
    onOutput: () => {
      const now = Date.now();
      if (now - lastInput.current > echo) lastOutput.current = now;
    },
    onAttention: () => report.current.mark("attention"),
    onCommandEnd: (code) => {
      exitCode.current = code;
    },
  });
  if (!desktop) return <TerminalUnavailable file={file} />;
  const label = file ? `Neovim: ${file.path}:${file.line ?? 1}` : "Terminal";
  return (
    <div className="terminal-pane">
      {status && (
        <div className="terminal-notice" role="status">
          {status}
        </div>
      )}
      {error && (
        <div className="banner error" role="alert">
          {error}
        </div>
      )}
      <div ref={host} className="terminal-host" aria-label={label} />
    </div>
  );
}
