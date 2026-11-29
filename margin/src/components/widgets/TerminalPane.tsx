import { useRef } from "react";
import { useTerminalSession } from "../../hooks/useTerminalSession";
import { desktop } from "../../lib/api";
import type { FileReference } from "../../lib/fileReferences";
import { TerminalUnavailable } from "./TerminalUnavailable";
import "@xterm/xterm/css/xterm.css";
import "./TerminalPane.css";

/** A native terminal for the thread: Neovim when `file` is given, else a shell. */
export default function TerminalPane({ taskId, file }: { taskId: string; file?: FileReference }) {
  const host = useRef<HTMLDivElement>(null);
  const { status, error } = useTerminalSession(host, taskId, file);
  if (!desktop) return <TerminalUnavailable file={file} />;
  const label = file ? `Neovim: ${file.path}:${file.line ?? 1}` : "Task terminal";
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
