import { LoaderCircle, RefreshCw, Square } from "lucide-react";
import { interruptible, statusLabel, working } from "../../lib/format";
import type { Task } from "../../lib/types";

interface WorkspaceHeaderProps {
  task: Task;
  agent: string;
  /** Shows the review actions, which only the Change brief widget has. */
  brief: boolean;
  busy: boolean;
  pending: boolean;
  capture: () => void;
  refresh: () => void;
  /** Missing in Chat, whose composer has its own Interrupt button. */
  interrupt?: () => void;
}

/** The thread's status, with Interrupt while the agent works and the brief's review actions. */
export function WorkspaceHeader(props: WorkspaceHeaderProps) {
  const { task, agent, brief, busy, pending, capture, refresh, interrupt } = props;
  const active = working(task);
  return (
    <header className="widget-actions">
      <div className="row between">
        <span className={`status ${task.status}`}>
          {active && <LoaderCircle className="spin" size={12} />}
          {statusLabel(task.status, agent)}
        </span>
        <div className="row task-actions">
          {brief && !!task.repoPath && (
            <>
              <button onClick={capture} disabled={busy}>
                <RefreshCw size={13} />
                {task.status === "reviewing" ? "Preparing review…" : "Capture change review"}
              </button>
              <button className="quiet" disabled={pending} onClick={refresh}>
                Refresh task
              </button>
            </>
          )}
          {interruptible(task) && interrupt && (
            <button className="danger" onClick={interrupt}>
              <Square size={12} />
              Interrupt
            </button>
          )}
        </div>
      </div>
    </header>
  );
}
