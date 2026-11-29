import type { Message } from "../../lib/types";
import { ToolMessage } from "./ToolMessage";

/** Consecutive tool calls, collapsed under a count. */
export function ToolCallGroup({ messages }: { messages: Message[] }) {
  const noun = messages.length === 1 ? "call" : "calls";
  return (
    <details className="tool-group">
      <summary>
        {messages.length} tool {noun}
      </summary>
      <div className="tool-calls">
        {messages.map((message) => (
          <ToolMessage key={message.id} message={message} />
        ))}
      </div>
    </details>
  );
}
