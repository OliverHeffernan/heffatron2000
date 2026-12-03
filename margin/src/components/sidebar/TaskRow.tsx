import { Archive, ArchiveRestore, Check } from "lucide-react";
import { working } from "../../lib/format";
import type { Task } from "../../lib/types";

interface TaskRowProps {
  task: Task;
  selected: boolean;
  /** Finished since the user last viewed it. */
  unread: boolean;
  label: string;
  select: () => void;
  onArchive?: (archived: boolean) => void;
}

function projectName(task: Task) {
  return task.repoPath.split(/[\\/]/).filter(Boolean).at(-1) || task.repoPath || "No project";
}

/** A thread in the sidebar: its title over its status and project, and an archive button.
 *  The branch shows in its tooltip and, once selected, in the toolbar. */
export function TaskRow({ task, selected, unread, label, select, onArchive }: TaskRowProps) {
  const blocked =
    !task.archived &&
    (working(task) || task.status === "needsApproval" || task.approvals.length > 0);
  const action = task.archived ? "Restore" : "Archive";
  const ArchiveIcon = task.archived ? ArchiveRestore : Archive;
  return (
    <span className={`task-row${onArchive ? " has-archive-action" : ""}`}>
      <button
        className="task-card"
        aria-current={selected ? "page" : undefined}
        title={task.repoPath ? `${task.repoPath} · ${task.branch || "Preparing worktree"}` : "No project"}
        onClick={select}
      >
        <span className="task-card-title">{task.title}</span>
        <span className="task-card-meta">
          <span className={`task-card-status ${task.status}`}>
            {unread ? (
              <span
                className="done-indicator"
                aria-label="Done, not yet viewed"
                title="Finished since you last viewed this thread. This is not a check result."
              >
                <Check size={11} aria-hidden="true" /> Done
              </span>
            ) : (
              <>
                <span className="status-dot" />
                {label}
              </>
            )}
          </span>
          <span className="task-project">{projectName(task)}</span>
        </span>
      </button>
      {onArchive && (
        <button
          type="button"
          className="task-archive-action"
          aria-label={`${action} thread: ${task.title}`}
          title={
            blocked
              ? "Stop or finish this thread and resolve approvals before archiving it."
              : `${action} thread`
          }
          disabled={blocked}
          onClick={() => onArchive(!task.archived)}
        >
          <ArchiveIcon size={14} aria-hidden="true" />
        </button>
      )}
    </span>
  );
}
