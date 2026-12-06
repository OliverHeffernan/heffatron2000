import { lazy, memo, Suspense, useMemo, useState } from "react";
import { SquareTerminal } from "lucide-react";
import { desktop } from "../../lib/api";
import type { Message } from "../../lib/types";
import { parseStyledTranscript } from "../../lib/terminalTranscript";
import { MessageTime } from "./MessageTime";

const InlineTerminalSession = lazy(() => import("./InlineTerminalSession"));

/** Terminals whose shell already closed in this run; a new shell would overwrite their history. */
const ended = new Set<string>();

/** A saved transcript, in its saved colours when it has them, else as plain text. */
function Transcript({ message }: { message: Message }) {
  const runs = useMemo(
    () => (message.styled ? parseStyledTranscript(message.styled) : undefined),
    [message.styled],
  );
  return (
    <pre className="inline-terminal-transcript">
      {runs
        ? runs.map((run, index) =>
            run.style ? (
              <span key={index} style={run.style}>
                {run.text}
              </span>
            ) : (
              run.text
            ),
          )
        : message.text}
    </pre>
  );
}

function shared(message: Message) {
  return new TextEncoder().encode(message.text).length <= (message.delivered ?? 0);
}

/** A shell in the chat, opened with /term. What it shows reaches the agent with the next turn. */
export const InlineTerminal = memo(function InlineTerminal({ taskId, message }: { taskId?: string; message: Message }) {
  // Decided once: a reopened chat shows the saved transcript instead of a fresh shell.
  const [live] = useState(
    () => desktop && !!taskId && !message.text && !ended.has(message.id),
  );
  const note = !message.text
    ? live && "Shared with the agent on your next message"
    : shared(message)
      ? "Shared with the agent"
      : "New output is shared on your next message";
  return (
    <article className="message inline-terminal" data-widget={live ? "terminal" : undefined}>
      <div className="message-label">
        <SquareTerminal size={13} aria-hidden="true" />
        <span>Terminal</span>
        {note && <span className="inline-terminal-note">{note}</span>}
        <MessageTime createdAt={message.createdAt} />
      </div>
      {live && taskId ? (
        <Suspense fallback={<div className="terminal-notice">Opening local shell…</div>}>
          <InlineTerminalSession
            taskId={taskId}
            message={message}
            onClose={() => ended.add(message.id)}
          />
        </Suspense>
      ) : !desktop && !message.text ? (
        <p className="inline-terminal-closed">
          The browser demo has no shell. Open heffatron2000’s desktop app to use /term.
        </p>
      ) : message.text ? (
        <Transcript message={message} />
      ) : (
        <p className="inline-terminal-closed">This terminal closed without output.</p>
      )}
    </article>
  );
});
