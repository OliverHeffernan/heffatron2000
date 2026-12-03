import { LoaderCircle, Square } from "lucide-react";
import { interruptible, statusLabel, working } from "../../lib/format";
import type { Task } from "../../lib/types";

interface WorkspaceHeaderProps {
  task: Task;
  agent: string;
  /** Missing in Chat, whose composer has its own Interrupt button. */
  interrupt?: () => void;
}

/** The thread's status, with Interrupt while the agent works. */
export function WorkspaceHeader({ task, agent, interrupt }: WorkspaceHeaderProps) {
  const active = working(task);
  return (
    <header className="widget-actions">
      <div className="row between">
        <span className={`status ${task.status}`}>
          {active && <LoaderCircle className="spin" size={12} />}
          {statusLabel(task.status, agent)}
        </span>
        <div className="row task-actions">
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
