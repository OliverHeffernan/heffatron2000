import { memo, useState } from "react";
import { desktop } from "../../lib/api";
import { showNativeMessageMenu } from "../../lib/messageMenu";
import type { Message } from "../../lib/types";
import { RichText, type FileLinks } from "../markdown/RichText";
import { MessageAttachments } from "./MessageAttachments";
import { MessageMenu, type MessageMenuPosition } from "./MessageMenu";

interface UserMessageProps extends FileLinks {
  message: Message;
}

/** A message the user sent to the agent. Right-click shows when it was sent and lets you copy it. */
export const UserMessage = memo(function UserMessage({ message, worktreePath, openFile }: UserMessageProps) {
  const [menu, setMenu] = useState<MessageMenuPosition | null>(null);
  return (
    <article
      className="message user"
      onContextMenu={(event) => {
        event.preventDefault();
        if (desktop) void showNativeMessageMenu(message.createdAt, message.text);
        else setMenu({ x: event.clientX, y: event.clientY });
      }}
    >
      {message.text && (
        <RichText text={message.text} worktreePath={worktreePath} openFile={openFile} />
      )}
      {!!message.attachments?.length && <MessageAttachments attachments={message.attachments} />}
      {menu && (
        <MessageMenu
          position={menu}
          createdAt={message.createdAt}
          text={message.text}
          close={() => setMenu(null)}
        />
      )}
    </article>
  );
});
