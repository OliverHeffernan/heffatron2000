import { createContext, useContext, useId, useState, type ReactNode } from "react";
import { Check, ChevronRight, CircleAlert, Clock, LoaderCircle, Send } from "lucide-react";
import { AllTasks, OpenSubThread, SelectThread } from "../../lib/allTasks";
import type { Message, Task } from "../../lib/types";
import { RichText } from "../markdown/RichText";
import { subThreadStatus, SubThreadStatusIcon } from "./SubThreadMessage";
import "./SubThreadMessage.css";
import "./SentMessageCard.css";

/** The thread and message a rendered reply belongs to, so a send-message block in it
 *  can tell whether its messages were delivered. Unset outside a chat's messages. */
export const MessageOrigin = createContext<{ taskId?: string; messageId: string } | null>(null);

/** Whether the reply being rendered is still streaming in: the last message of a thread
 *  that is still working, so its code blocks may be incomplete. */
export function useStreamingReply() {
  const tasks = useContext(AllTasks);
  const origin = useContext(MessageOrigin);
  const sender = origin?.taskId ? tasks.find((task) => task.id === origin.taskId) : undefined;
  return (
    !!sender && ["running", "asking"].includes(sender.status) && sender.messages.at(-1)?.id === origin?.messageId
  );
}

interface SentMessage {
  to: string;
  text: string;
}

/** The entries of a send-message block, or null when it is not (yet) a valid array of
 *  {to, text} objects, as while it is still streaming in. */
function parseSentMessages(code: string): SentMessage[] | null {
  let value: unknown;
  try {
    value = JSON.parse(code);
  } catch {
    return null;
  }
  if (!Array.isArray(value)) return null;
  const valid = value.every(
    (item) =>
      item !== null &&
      typeof item === "object" &&
      typeof (item as SentMessage).to === "string" &&
      typeof (item as SentMessage).text === "string",
  );
  return valid ? (value as SentMessage[]) : null;
}

type Delivery =
  | { state: "pending" }
  | { state: "delivered" }
  | { state: "queued" }
  | { state: "undelivered"; reason: string };

/** The sender's messages from this reply up to the next turn: the backend's notes about
 *  this reply's messages are among them. Null when the reply is not found. */
function turnAfter(sender: Task, messageId: string) {
  const index = sender.messages.findIndex((message) => message.id === messageId);
  if (index < 0) return null;
  const rest = sender.messages.slice(index + 1);
  const end = rest.findIndex((message) => message.role === "user" || message.role === "thread");
  return { message: sender.messages[index], after: end < 0 ? rest : rest.slice(0, end), last: end < 0 };
}

/** Whether a message reached its recipient, from what the backend records: a failure is
 *  a note in the sender's chat, and a delivery is a "thread" message in the recipient's. */
function deliveryOf(entry: SentMessage, sender: Task | undefined, recipient: Task | undefined, messageId: string): Delivery | null {
  if (!sender) return null;
  const turn = turnAfter(sender, messageId);
  if (!turn) return null;
  const to = entry.to.trim();
  const names = [`thread ${to}`];
  if (recipient) names.push(`"${recipient.title}"`);
  for (const note of turn.after) {
    if (note.role !== "system") continue;
    const none = note.text.match(/^No messages were sent: ([\s\S]*)$/);
    if (none) return { state: "undelivered", reason: none[1] };
    for (const name of names) {
      const prefix = `Your message to ${name} was not delivered: `;
      if (note.text.startsWith(prefix)) return { state: "undelivered", reason: note.text.slice(prefix.length) };
    }
  }
  if (to === sender.id) return { state: "undelivered", reason: "a thread cannot message itself." };
  const since = Date.parse(turn.message.createdAt);
  const arrived = recipient?.messages.some(
    (message: Message) =>
      message.role === "thread" &&
      message.from === sender.id &&
      message.text === entry.text &&
      !(Date.parse(message.createdAt) < since),
  );
  if (arrived) return { state: "delivered" };
  // Messages are sent when the turn ends.
  if (turn.last && ["running", "asking"].includes(sender.status)) return { state: "pending" };
  return recipient ? { state: "queued" } : null;
}

function DeliveryLabel({ delivery }: { delivery: Delivery }) {
  switch (delivery.state) {
    case "pending":
      return (
        <span className="sent-message-delivery pending" title="Sent when this turn ends">
          <Clock size={11} aria-hidden="true" />
          Sends after this turn
        </span>
      );
    case "delivered":
      return (
        <span className="sent-message-delivery delivered">
          <Check size={11} aria-hidden="true" />
          Delivered
        </span>
      );
    case "queued":
      return (
        <span className="sent-message-delivery queued" title="Waiting until the recipient can take it">
          <Clock size={11} aria-hidden="true" />
          Queued
        </span>
      );
    case "undelivered":
      return (
        <span className="sent-message-delivery undelivered">
          <CircleAlert size={11} aria-hidden="true" />
          Not delivered
        </span>
      );
  }
}

/** One message an agent's reply sent to another thread: a card that opens the recipient
 *  in the chat's modal, with a disclosure that shows the whole message. */
function SentMessageCard({ entry }: { entry: SentMessage }) {
  const tasks = useContext(AllTasks);
  const origin = useContext(MessageOrigin);
  const openInModal = useContext(OpenSubThread);
  const selectThread = useContext(SelectThread);
  const [expanded, setExpanded] = useState(false);
  const bodyId = useId();
  const to = entry.to.trim();
  const recipient = tasks.find((task) => task.id === to);
  const sender = origin?.taskId ? tasks.find((task) => task.id === origin.taskId) : undefined;
  const delivery = origin ? deliveryOf(entry, sender, recipient, origin.messageId) : null;
  const status = recipient && subThreadStatus(recipient);
  const name = recipient?.title ?? `thread ${to.slice(0, 8)}`;
  return (
    <div className="sent-message" data-thread-id={to}>
      <div className="sent-message-row">
        <button
          type="button"
          className="sent-message-open"
          title={recipient ? `Open ${recipient.title}` : "This thread is not in your history"}
          disabled={!recipient}
          onClick={() => (openInModal ?? selectThread)(to)}
        >
          <span className="sent-message-heading">
            <Send className="sent-message-icon" size={13} aria-hidden="true" />
            <span className="sent-message-to">
              Message to <span className="sent-message-name">{name}</span>
            </span>
            {status ? (
              <span className={`sub-thread-status ${status.status}`}>
                <SubThreadStatusIcon status={status.status} />
                {status.text}
              </span>
            ) : (
              <span className="sub-thread-status">unknown thread</span>
            )}
          </span>
          {!expanded && <span className="sent-message-preview">{entry.text}</span>}
          {delivery && <DeliveryLabel delivery={delivery} />}
        </button>
        <button
          type="button"
          className="icon sent-message-toggle"
          aria-expanded={expanded}
          aria-controls={bodyId}
          aria-label={expanded ? "Hide message" : "Show whole message"}
          title={expanded ? "Hide message" : "Show whole message"}
          onClick={() => setExpanded((value) => !value)}
        >
          <ChevronRight size={14} aria-hidden="true" />
        </button>
      </div>
      {expanded && (
        <div className="sent-message-body" id={bodyId}>
          <RichText text={entry.text} />
        </div>
      )}
      {delivery?.state === "undelivered" && <p className="sent-message-reason">{delivery.reason}</p>}
    </div>
  );
}

/** A reply's send-message block as a stack of cards, one per message. A block that does
 *  not parse is shown as `fallback`, its code, except while the reply is still streaming,
 *  when a placeholder stands in until the JSON is complete. */
export function SentMessages({ code, fallback }: { code: string; fallback: ReactNode }) {
  const streaming = useStreamingReply();
  const entries = parseSentMessages(code);
  if (!entries) {
    if (!streaming) return <>{fallback}</>;
    return (
      <div className="sent-messages">
        <div className="sent-message placeholder">
          <LoaderCircle className="spin" size={12} aria-hidden="true" />
          Writing messages to other threads…
        </div>
      </div>
    );
  }
  if (!entries.length) return null;
  return (
    <div className="sent-messages" role="group" aria-label="Messages to other threads">
      {entries.map((entry, index) => (
        <SentMessageCard key={index} entry={entry} />
      ))}
    </div>
  );
}
