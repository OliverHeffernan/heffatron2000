import { memo, useEffect, useState } from "react";
import type { FileReference } from "../../lib/fileReferences";
import { inTurn } from "../../lib/format";
import { powershellCommand } from "../../lib/shellCommand";
import type { Message, Task } from "../../lib/types";
import { Messages } from "../messages/Messages";

interface ConversationProps {
  task: Task;
  agent: string;
  openFile: (reference: FileReference) => void;
}

/** The Chat widget's messages, with a working indicator while the agent is busy. */
export const Conversation = memo(function Conversation({ task, agent, openFile }: ConversationProps) {
  return (
    <div className="coding">
      {!task.messages.length && (
        <div className="empty compact">
          What would you like to change? Give {agent} a goal and how you will know it works.
        </div>
      )}
      <Messages
        messages={task.messages}
        label="Coding conversation"
        taskId={task.id}
        worktreePath={task.worktreePath}
        openFile={openFile}
      />
      {inTurn(task) && <Working task={task} />}
    </div>
  );
});

/** What the agent is doing now, from the latest message of its turn. */
function doing(latest: Message | undefined) {
  if (latest?.role === "tool") {
    if (latest.text.startsWith("File changes: ")) return "Editing files";
    const command = (powershellCommand(latest.text) ?? latest.text).split("\n")[0].trim();
    return command ? `Running ${command}` : "Running a tool";
  }
  if (latest?.role === "assistant") return "Writing";
  return "Thinking";
}

/** Whole seconds as "42s" or "3m 05s". */
function elapsed(seconds: number) {
  if (seconds < 60) return `${seconds}s`;
  return `${Math.floor(seconds / 60)}m ${String(seconds % 60).padStart(2, "0")}s`;
}

/** The end of a running turn's chat: what the agent is doing now, and for how long. */
function Working({ task }: { task: Task }) {
  const since = new Date(task.statusSince ?? task.createdAt).getTime();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const seconds = Number.isFinite(since) ? Math.max(0, Math.floor((now - since) / 1000)) : null;
  return (
    <p className="activity" role="status">
      <span className="activity-dot" aria-hidden="true" />
      <span className="activity-doing">{doing(task.messages.at(-1))}</span>
      {seconds !== null && <span className="activity-time">{elapsed(seconds)}</span>}
    </p>
  );
}
