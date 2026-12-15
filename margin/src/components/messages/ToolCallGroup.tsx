import { ChevronRight, FilePen, SquareTerminal } from "lucide-react";
import { fileDiffs } from "../../lib/diff";
import { powershellCommand } from "../../lib/shellCommand";
import type { Message } from "../../lib/types";
import { programIcon } from "../panes/programIcons";
import { ToolMessage } from "./ToolMessage";

/** The first line of a tool call, to name it in one quiet row. */
function preview(message: Message) {
  if (message.text.startsWith("File changes: ")) {
    const files = fileDiffs(message.text.slice("File changes: ".length));
    if (!files) return "Changed files";
    const name = files[0].path.split(/[\\/]/).pop();
    return files.length === 1 ? `Edited ${name}` : `Edited ${name} and ${files.length - 1} more`;
  }
  const line = (powershellCommand(message.text) ?? message.text).split("\n").find((text) => text.trim() && !text.startsWith("```"));
  return line?.trim() ?? "Tool call";
}

/** Consecutive tool calls, collapsed to one row naming the latest call and the count. */
export function ToolCallGroup({ messages }: { messages: Message[] }) {
  const latest = messages.at(-1)!;
  const powershell = powershellCommand(latest.text) !== null;
  const Icon = latest.text.startsWith("File changes: ") ? FilePen : SquareTerminal;
  const PowerShell = programIcon("powershell");
  const noun = messages.length === 1 ? "call" : "calls";
  return (
    <details className="tool-group">
      <summary>
        <ChevronRight className="tool-group-chevron" size={13} aria-hidden="true" />
        {powershell ? (
          <PowerShell size={10} aria-hidden="true" />
        ) : (
          <Icon size={14} aria-hidden="true" />
        )}
        <span className="tool-group-preview">{preview(latest)}</span>
        <span className="tool-group-count">
          {messages.length} tool {noun}
        </span>
      </summary>
      <div className="tool-calls">
        {messages.map((message) => (
          <ToolMessage key={message.id} message={message} />
        ))}
      </div>
    </details>
  );
}
