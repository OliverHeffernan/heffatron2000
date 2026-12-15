import { memo } from "react";
import { powershellCommand } from "../../lib/shellCommand";
import type { Message } from "../../lib/types";
import { programIcon } from "../panes/programIcons";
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
  const powershell = changes || markdown ? null : powershellCommand(message.text);
  const PowerShell = programIcon("powershell");
  return (
    <article className="tool-call" aria-label="Tool call">
      <MessageTime createdAt={message.createdAt} />
      {markdown && <RichText text={message.text} tool />}
      {powershell !== null && (
        <div className="tool-call-shell">
          <span title="Runs in PowerShell">
            <PowerShell size={11} aria-hidden="true" />
          </span>
          <pre tabIndex={0} title={message.text}>
            <Code text={powershell} language="powershell" />
          </pre>
        </div>
      )}
      {!markdown && powershell === null && (
        <pre tabIndex={0}>
          <Code text={changes ?? message.text} language={changes ? "json" : "bash"} />
        </pre>
      )}
    </article>
  );
});
