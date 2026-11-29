import { CircleAlert } from "lucide-react";
import type { Task } from "../../lib/types";

interface WidgetAttentionProps {
  task: Task;
  openChat: () => void;
}

/** Points widgets other than Chat at an approval or error waiting in the chat. */
export function WidgetAttention({ task, openChat }: WidgetAttentionProps) {
  const needed = task.approvals.length > 0 || !!task.error || task.status === "error";
  if (!needed) return null;
  return (
    <button className="widget-attention" onClick={openChat}>
      <CircleAlert size={13} />
      {task.approvals.length ? "Approval needed" : "Task needs attention"} · open chat
    </button>
  );
}
