import { memo } from "react";
import type { Message } from "../../lib/types";
import { Code } from "../Code";
import { RichText } from "../markdown/RichText";
import { MessageTime } from "./MessageTime";

const fileChanges = "File changes: ";

/** One tool call: a command, a summary of file changes, or Markdown from another tool. */
export const ToolMessage = memo(function ToolMessage({ message }: { message: Message }) {
  const changes = message.text.startsWith(fileChanges)
    ? message.text.slice(fileChanges.length)
    : null;
  const markdown = message.text.includes("```");
  return (
    <article className="tool-call" aria-label="Tool call">
      <MessageTime createdAt={message.createdAt} />
      {markdown && <RichText text={message.text} tool />}
      {!markdown && (
        <pre tabIndex={0}>
          <Code text={changes ?? message.text} language={changes ? "json" : "bash"} />
        </pre>
      )}
    </article>
  );
});
