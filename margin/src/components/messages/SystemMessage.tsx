import { memo } from "react";
import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageTime } from "./MessageTime";

interface SystemMessageProps extends FileLinks {
  message: Message;
}

/** A note from heffatron2000 itself, such as how the thread's checkout was set up. */
export const SystemMessage = memo(function SystemMessage({ message, worktreePath, openFile }: SystemMessageProps) {
  return (
    <article className="message system">
      <div className="message-label">
        <MessageTime createdAt={message.createdAt} />
      </div>
      <RichText text={message.text} worktreePath={worktreePath} openFile={openFile} />
    </article>
  );
});
