import { memo } from "react";
import { useHarnesses } from "../../lib/harnesses";
import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageTime } from "./MessageTime";

interface AssistantMessageProps extends FileLinks {
  message: Message;
  /** The agent that wrote the reply, shown with its icon above it. */
  harness?: string;
}

/** A reply from the agent. Only replies may render HTML artifacts. */
export const AssistantMessage = memo(function AssistantMessage({ message, harness, worktreePath, openFile }: AssistantMessageProps) {
  const agent = useHarnesses().harnesses.find((item) => item.id === harness);
  return (
    <article className="message assistant">
      <div className="message-label">
        {agent && (
          <span className="message-author">
            {/* Trusted markup from the backend's harness list, never from agent output. */}
            <span
              className="message-author-icon"
              aria-hidden="true"
              dangerouslySetInnerHTML={{ __html: agent.icon }}
            />
            {agent.name}
          </span>
        )}
        <MessageTime createdAt={message.createdAt} />
      </div>
      <RichText text={message.text} artifacts worktreePath={worktreePath} openFile={openFile} />
    </article>
  );
});
