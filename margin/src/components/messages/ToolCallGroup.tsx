import { ChevronRight, FilePen, SquareTerminal } from "lucide-react";
import type { Message } from "../../lib/types";
import { ToolMessage } from "./ToolMessage";

/** The first line of a tool call, to name it in one quiet row. */
function preview(message: Message) {
  if (message.text.startsWith("File changes: ")) return "Changed files";
  const line = message.text.split("\n").find((text) => text.trim() && !text.startsWith("```"));
  return line?.trim() ?? "Tool call";
}

/** Consecutive tool calls, collapsed to one row naming the latest call and the count. */
export function ToolCallGroup({ messages }: { messages: Message[] }) {
  const latest = messages.at(-1)!;
  const Icon = latest.text.startsWith("File changes: ") ? FilePen : SquareTerminal;
  const noun = messages.length === 1 ? "call" : "calls";
  return (
    <details className="tool-group">
      <summary>
        <ChevronRight className="tool-group-chevron" size={13} aria-hidden="true" />
        <Icon size={14} aria-hidden="true" />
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
