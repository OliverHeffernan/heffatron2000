import { useCallback, useEffect, useRef, useState } from "react";
import type { Terminal } from "@xterm/xterm";
import { useTerminalSession } from "../../hooks/useTerminalSession";
import { api } from "../../lib/api";
import type { Message } from "../../lib/types";
import "@xterm/xterm/css/xterm.css";
import "../widgets/TerminalPane.css";

const SAVE_EVERY_MS = 1000;

/** The terminal's scrollback and screen as plain text, with wrapped lines joined. */
function transcript(terminal: Terminal) {
  const buffer = terminal.buffer.active;
  const lines: string[] = [];
  for (let index = 0; index < buffer.length; index++) {
    const line = buffer.getLine(index);
    if (!line) continue;
    const text = line.translateToString(true);
    if (line.isWrapped && lines.length) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  while (lines.length && !lines.at(-1)?.trim()) lines.pop();
  return lines.join("\n");
}

interface InlineTerminalSessionProps {
  taskId: string;
  message: Message;
  /** Called when the shell closes, after its transcript is saved for the last time. */
  onClose: () => void;
}

/** The live shell of an inline terminal, which saves its transcript as it changes. */
export default function InlineTerminalSession({
  taskId,
  message,
  onClose,
}: InlineTerminalSessionProps) {
  const host = useRef<HTMLDivElement>(null);
  const timer = useRef<number | undefined>(undefined);
  const [error, setError] = useState("");
  const save = useCallback(
    (terminal: Terminal) => {
      const text = transcript(terminal);
      api.saveTerminalTranscript(taskId, message.id, text).catch(() => {
        setError("This terminal's transcript could not be saved for the agent.");
      });
    },
    [taskId, message.id],
  );
  // Saving re-renders the thread, so output is saved at most once a second.
  const activity = useCallback(
    (terminal: Terminal, closing?: boolean) => {
      if (closing) {
        window.clearTimeout(timer.current);
        timer.current = undefined;
        save(terminal);
        onClose();
      } else if (timer.current === undefined) {
        timer.current = window.setTimeout(() => {
          timer.current = undefined;
          save(terminal);
        }, SAVE_EVERY_MS);
      }
    },
    [save, onClose],
  );
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const { status, error: sessionError } = useTerminalSession(host, { taskId }, undefined, { onActivity: activity });
  return (
    <>
      {status && (
        <div className="terminal-notice" role="status">
          {status}
        </div>
      )}
      {(error || sessionError) && (
        <div className="banner error" role="alert">
          {sessionError || error}
        </div>
      )}
      <div ref={host} className="inline-terminal-host" aria-label="Inline terminal" />
    </>
  );
}
