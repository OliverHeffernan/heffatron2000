import { useContext, useState } from "react";
import { CircleAlert, LoaderCircle, MessageCircleQuestion, ShieldAlert, Square } from "lucide-react";
import { AllTasks, OpenSubThread, SelectThread } from "../../lib/allTasks";
import { api } from "../../lib/api";
import { errorText, interruptible } from "../../lib/format";
import { useHarnesses } from "../../lib/harnesses";
import type { Task } from "../../lib/types";
import "./SubThreadMessage.css";

const statusText: Record<Task["status"], string> = {
  idle: "Done",
  running: "Working",
  asking: "Needs your answer",
  needsApproval: "Needs approval",
  error: "Failed",
  interrupted: "Stopped",
};

/** A sub-thread's status, as its card and its modal show it. */
export function subThreadStatus(task: Task) {
  const status = task.approvals.length ? "needsApproval" : task.status;
  const replied = task.messages.some((message) => message.role === "assistant");
  const fresh = task.status === "idle" && !replied;
  return { status, text: fresh ? "Starting" : statusText[status] };
}

/** The status icon beside a sub-thread's status text. */
export function SubThreadStatusIcon({ status }: { status: Task["status"] }) {
  if (status === "running") return <LoaderCircle className="spin" size={12} />;
  if (status === "asking") return <MessageCircleQuestion size={12} />;
  if (status === "needsApproval") return <ShieldAlert size={12} />;
  if (status === "error") return <CircleAlert size={12} />;
  return null;
}

/** A sub-thread the agent started, shown in its parent's chat as a card that opens its
 *  conversation in a modal over that chat. */
export function SubThreadMessage({ id }: { id: string }) {
  const task = useContext(AllTasks).find((item) => item.id === id);
  const openSubThread = useContext(OpenSubThread);
  const selectThread = useContext(SelectThread);
  const { harnesses } = useHarnesses();
  const [error, setError] = useState<string | null>(null);
  if (!task) return <div className="sub-thread missing">Sub-thread unavailable</div>;
  const harness = harnesses.find((item) => item.id === task.harness);
  const { status, text } = subThreadStatus(task);
  return (
    <div className="sub-thread" data-thread-id={task.id}>
      <button
        type="button"
        className="sub-thread-open"
        title="Open sub-thread"
        onClick={() => (openSubThread ?? selectThread)(task.id)}
      >
        {/* Trusted markup from the backend's harness list, never from agent output. */}
        <span
          className="sub-thread-icon"
          aria-label={harness?.name ?? task.harness}
          role="img"
          dangerouslySetInnerHTML={{ __html: harness?.icon ?? "" }}
        />
        <span className="sub-thread-title">{task.title}</span>
        <span className={`sub-thread-status ${status}`}>
          <SubThreadStatusIcon status={status} />
          {text}
        </span>
      </button>
      {interruptible(task) && (
        <button
          type="button"
          className="icon sub-thread-stop"
          aria-label={`Stop ${task.title}`}
          title="Stop sub-thread"
          onClick={() => {
            setError(null);
            api.interrupt(task.id).catch((failure) => setError(errorText(failure)));
          }}
        >
          <Square size={11} />
        </button>
      )}
      {error && (
        <p className="sub-thread-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
