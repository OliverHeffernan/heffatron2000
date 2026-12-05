import { memo } from "react";
import { LoaderCircle } from "lucide-react";
import type { FileReference } from "../../lib/fileReferences";
import { statusLabel, working } from "../../lib/format";
import type { Task } from "../../lib/types";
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
        harness={task.harness}
        worktreePath={task.worktreePath}
        openFile={openFile}
      />
      {working(task) && (
        <p className="activity" role="status">
          <LoaderCircle className="spin" size={14} />
          {statusLabel(task.status, agent)} — updates appear here.
        </p>
      )}
    </div>
  );
});
