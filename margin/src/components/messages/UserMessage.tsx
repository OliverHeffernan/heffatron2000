import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageAttachments } from "./MessageAttachments";
import { MessageTime } from "./MessageTime";

interface UserMessageProps extends FileLinks {
  message: Message;
}

/** A message the user sent to the agent. */
export function UserMessage({ message, worktreePath, openFile }: UserMessageProps) {
  return (
    <article className="message user">
      <div className="message-label">
        <MessageTime createdAt={message.createdAt} />
      </div>
      {message.text && (
        <RichText text={message.text} worktreePath={worktreePath} openFile={openFile} />
      )}
      {!!message.attachments?.length && <MessageAttachments attachments={message.attachments} />}
    </article>
  );
}
