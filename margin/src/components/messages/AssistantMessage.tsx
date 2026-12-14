import { memo } from "react";
import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageTime } from "./MessageTime";

interface AssistantMessageProps extends FileLinks {
  message: Message;
}

/** A reply from the agent. Only replies may render HTML artifacts. */
export const AssistantMessage = memo(function AssistantMessage({ message, worktreePath, openFile }: AssistantMessageProps) {
  return (
    <article className="message assistant">
      <div className="message-label">
        <MessageTime createdAt={message.createdAt} />
      </div>
      <RichText text={message.text} artifacts worktreePath={worktreePath} openFile={openFile} />
    </article>
  );
});
