import { useContext, useState } from "react";
import { CircleAlert, LoaderCircle, ShieldAlert, Square } from "lucide-react";
import { AllTasks } from "../../lib/allTasks";
import { api } from "../../lib/api";
import { errorText } from "../../lib/format";
import { useHarnesses } from "../../lib/harnesses";
import type { Task } from "../../lib/types";
import { Messages } from "./Messages";
import { SubThreadApproval } from "./SubThreadApproval";
import "./SubThreadMessage.css";

const statusText: Record<Task["status"], string> = {
  idle: "Done",
  running: "Working",
  reviewing: "Working",
  asking: "Working",
  needsApproval: "Needs approval",
  error: "Failed",
  interrupted: "Stopped",
};

/** A sub-thread the agent started, shown in its parent's chat with its own conversation. */
export function SubThreadMessage({ id }: { id: string }) {
  const task = useContext(AllTasks).find((item) => item.id === id);
  const { harnesses } = useHarnesses();
  const [error, setError] = useState<string | null>(null);
  if (!task) return <div className="sub-thread missing">Sub-thread unavailable</div>;
  const harness = harnesses.find((item) => item.id === task.harness);
  const working = ["running", "reviewing", "asking"].includes(task.status);
  const status = task.approvals.length ? "needsApproval" : task.status;
  const replied = task.messages.some((message) => message.role === "assistant");
  const fresh = task.status === "idle" && !replied;
  const act = (action: () => Promise<unknown>) => {
    setError(null);
    action().catch((failure) => setError(errorText(failure)));
  };
  return (
    <details
      className="sub-thread"
      data-thread-id={task.id}
      open={task.approvals.length > 0 || undefined}
    >
      <summary>
        {/* Trusted markup from the backend's harness list, never from agent output. */}
        <span
          className="sub-thread-icon"
          aria-label={harness?.name ?? task.harness}
          role="img"
          dangerouslySetInnerHTML={{ __html: harness?.icon ?? "" }}
        />
        <span className="sub-thread-title">{task.title}</span>
        <span className={`sub-thread-status ${status}`}>
          {working && <LoaderCircle className="spin" size={12} />}
          {status === "needsApproval" && <ShieldAlert size={12} />}
          {status === "error" && <CircleAlert size={12} />}
          {fresh ? "Starting" : statusText[status]}
        </span>
        {(working || task.status === "needsApproval") && (
          <button
            type="button"
            className="icon sub-thread-stop"
            aria-label={`Stop ${task.title}`}
            title="Stop sub-thread"
            onClick={(event) => {
              event.preventDefault();
              act(() => api.interrupt(task.id));
            }}
          >
            <Square size={11} />
          </button>
        )}
      </summary>
      <div className="sub-thread-body">
        {(error || task.error) && (
          <p className="sub-thread-error" role="alert">
            {error || task.error}
          </p>
        )}
        {task.approvals.map((approval) => (
          <SubThreadApproval key={approval.id} taskId={task.id} approval={approval} act={act} />
        ))}
        <Messages
          messages={task.messages.filter(
            // The checkout-setup notice opens the chat; later system notes, such as an
            // undelivered message, still show.
            (message, index) => index > 0 || message.role !== "system",
          )}
          label={`Sub-thread: ${task.title}`}
          taskId={task.id}
          harness={task.harness}
        />
      </div>
    </details>
  );
}
