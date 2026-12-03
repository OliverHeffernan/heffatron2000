import type { Message } from "../../lib/types";
import type { FileLinks } from "../markdown/RichText";
import { AssistantMessage } from "./AssistantMessage";
import { InlineTerminal } from "./InlineTerminal";
import { SubThreadMessage } from "./SubThreadMessage";
import { SystemMessage } from "./SystemMessage";
import { ThreadMessage } from "./ThreadMessage";
import { ToolCallGroup } from "./ToolCallGroup";
import { UserMessage } from "./UserMessage";
import "./Messages.css";

interface MessagesProps extends FileLinks {
  messages: Message[];
  label: string;
  /** The thread the messages belong to, which inline terminals run in. */
  taskId?: string;
  /** The agent that replies, whose icon and name label its replies. */
  harness?: string;
}

/** Splits messages into runs, so consecutive tool calls share one group. */
function groupToolCalls(messages: Message[]) {
  const groups: Message[][] = [];
  for (const message of messages) {
    const previous = groups.at(-1);
    if (message.role === "tool" && previous?.[0].role === "tool") previous.push(message);
    else groups.push([message]);
  }
  return groups;
}

/** A thread's conversation, as a live log for screen readers. */
export function Messages(props: MessagesProps) {
  const { messages, label, taskId, harness, worktreePath, openFile } = props;
  const links = { worktreePath, openFile };
  return (
    <div
      className="messages"
      role="log"
      tabIndex={0}
      aria-label={label}
      aria-live="polite"
      aria-relevant="additions text"
    >
      {groupToolCalls(messages).map((group) => {
        const [first] = group;
        switch (first.role) {
          case "tool":
            return <ToolCallGroup key={first.id} messages={group} />;
          case "subthread":
            return <SubThreadMessage key={first.id} id={first.text} />;
          case "user":
            return <UserMessage key={first.id} message={first} {...links} />;
          case "assistant":
            return <AssistantMessage key={first.id} message={first} harness={harness} {...links} />;
          case "system":
            return <SystemMessage key={first.id} message={first} {...links} />;
          case "thread":
            return <ThreadMessage key={first.id} message={first} {...links} />;
          case "terminal":
            return <InlineTerminal key={first.id} taskId={taskId} message={first} />;
        }
      })}
    </div>
  );
}
