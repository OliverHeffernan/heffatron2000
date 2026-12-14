import { memo, useMemo } from "react";
import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageTime } from "./MessageTime";
import { MessageOrigin } from "./SentMessageCard";

interface AssistantMessageProps extends FileLinks {
  message: Message;
  /** The thread the reply belongs to, so its send-message cards can show delivery. */
  taskId?: string;
}

/** A reply from the agent. Only replies may render HTML artifacts. */
export const AssistantMessage = memo(function AssistantMessage({ message, taskId, worktreePath, openFile }: AssistantMessageProps) {
  const origin = useMemo(() => ({ taskId, messageId: message.id }), [taskId, message.id]);
  return (
    <article className="message assistant">
      <div className="message-label">
        <MessageTime createdAt={message.createdAt} />
      </div>
      <MessageOrigin.Provider value={origin}>
        <RichText text={message.text} artifacts worktreePath={worktreePath} openFile={openFile} />
      </MessageOrigin.Provider>
    </article>
  );
});
