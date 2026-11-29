import { createContext, useContext, useState } from "react";
import { CircleAlert, LoaderCircle, ShieldAlert, Square } from "lucide-react";
import { api } from "../lib/api";
import { useHarnesses } from "../lib/harnesses";
import { Messages } from "./Messages";
import type { Task } from "../lib/types";
import "./SubThreads.css";

/** Every task, so a chat can show the sub-threads its agent started. */
export const AllTasks = createContext<Task[]>([]);

const statusText: Record<Task["status"], string> = {
  idle: "Done",
  running: "Working",
  reviewing: "Working",
  asking: "Working",
  needsApproval: "Needs approval",
  error: "Failed",
  interrupted: "Stopped",
};

export function SubThreadRow({ id }: { id: string }) {
  const task = useContext(AllTasks).find(item => item.id === id);
  const { harnesses } = useHarnesses();
  const [error, setError] = useState<string | null>(null);
  if (!task) return <div className="sub-thread missing">Sub-thread unavailable</div>;
  const harness = harnesses.find(item => item.id === task.harness);
  const working = ["running", "reviewing", "asking"].includes(task.status);
  const status = task.approvals.length ? "needsApproval" : task.status;
  const fresh = task.status === "idle" && !task.messages.some(message => message.role === "assistant");
  const act = (action: () => Promise<unknown>) => {
    setError(null);
    action().catch(failure => setError(failure instanceof Error ? failure.message : String(failure)));
  };
  return <details className="sub-thread" open={task.approvals.length > 0 || undefined}>
    <summary>
      {/* Trusted markup from the backend's harness list, never from agent output. */}
      <span className="sub-thread-icon" aria-label={harness?.name ?? task.harness} role="img" dangerouslySetInnerHTML={{ __html: harness?.icon ?? "" }} />
      <span className="sub-thread-title">{task.title}</span>
      <span className={`sub-thread-status ${status}`}>
        {working && <LoaderCircle className="spin" size={12} />}
        {status === "needsApproval" && <ShieldAlert size={12} />}
        {status === "error" && <CircleAlert size={12} />}
        {fresh ? "Starting" : statusText[status]}
      </span>
      {working && <button type="button" className="icon sub-thread-stop" aria-label={`Stop ${task.title}`} title="Stop sub-thread"
        onClick={event => { event.preventDefault(); act(() => api.interrupt(task.id)); }}><Square size={11} /></button>}
    </summary>
    <div className="sub-thread-body">
      {(error || task.error) && <p className="sub-thread-error" role="alert">{error || task.error}</p>}
      {task.approvals.map(approval => <section className="sub-thread-approval" key={approval.id}>
        <p>{approval.reason}</p>
        <pre>{approval.command}</pre>
        <div className="row">
          <button className="primary" onClick={() => act(() => api.approve(task.id, approval.id, "accept"))}>Accept</button>
          <button onClick={() => act(() => api.approve(task.id, approval.id, "decline"))}>Decline</button>
        </div>
      </section>)}
      <Messages messages={task.messages.filter(message => message.role !== "system")} label={`Sub-thread: ${task.title}`} agent={harness?.name} />
    </div>
  </details>;
}
