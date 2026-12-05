import { memo, useContext } from "react";
import { AllTasks, SelectThread } from "../../lib/allTasks";
import { useHarnesses } from "../../lib/harnesses";
import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageTime } from "./MessageTime";

interface ThreadMessageProps extends FileLinks {
  message: Message;
}

/** A message another thread sent to this one, such as a sub-thread's report to its parent. */
export const ThreadMessage = memo(function ThreadMessage({ message, worktreePath, openFile }: ThreadMessageProps) {
  const sender = useContext(AllTasks).find((item) => item.id === message.from);
  const selectThread = useContext(SelectThread);
  const { harnesses } = useHarnesses();
  const harness = sender && harnesses.find((item) => item.id === sender.harness);
  return (
    <article className="message thread">
      <div className="message-label">
        {sender ? (
          <span className="thread-message-from">
            {/* Trusted markup from the backend's harness list, never from agent output. */}
            {harness?.icon && (
              <span
                className="thread-message-icon"
                aria-label={harness.name}
                role="img"
                dangerouslySetInnerHTML={{ __html: harness.icon }}
              />
            )}
            From
            <button
              type="button"
              className="thread-message-sender"
              title={sender.parentId ? "Show this sub-thread" : "Open this thread"}
              onClick={() => selectThread(sender.id)}
            >
              {sender.title}
            </button>
          </span>
        ) : (
          <span className="thread-message-from">From an unavailable thread</span>
        )}
        <MessageTime createdAt={message.createdAt} />
      </div>
      <RichText text={message.text} worktreePath={worktreePath} openFile={openFile} />
    </article>
  );
});
