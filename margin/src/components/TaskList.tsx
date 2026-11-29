import { useEffect, useState } from "react";
import { Archive, ArchiveRestore, Check } from "lucide-react";
import type { Task } from "../lib/types";
import "./TaskList.css";

const storageKey = "margin.viewed-completions";

export const working = (task: Task) =>
  ["running", "reviewing", "asking"].includes(task.status);

function completion(task: Task) {
  if (
    task.status !== "idle" ||
    task.error ||
    task.approvals.length ||
    (!task.snapshots.length &&
      !task.messages.some((message) => message.role === "assistant") &&
      !task.conversations.some((conversation) =>
        conversation.messages.some((message) => message.role === "assistant"),
      ))
  )
    return null;
  // Use saved result identities, not refresh times or evidence freshness.
  return JSON.stringify([
    task.messages.at(-1)?.id,
    task.snapshots.at(-1)?.id,
    task.conversations.map((conversation) => conversation.messages.at(-1)?.id),
  ]);
}

export function TaskList({
  tasks,
  selected,
  select,
  viewing,
  labels,
  onArchive,
  archivedView = false,
}: {
  tasks: Task[];
  selected: string;
  select: (id: string) => void;
  viewing: boolean;
  labels: Record<Task["status"], string>;
  onArchive?: (id: string, archived: boolean) => void;
  archivedView?: boolean;
}) {
  const [viewed, setViewed] = useState<Record<string, string>>(() => {
    try {
      const saved: unknown = JSON.parse(
        localStorage.getItem(storageKey) ?? "{}",
      );
      return saved && typeof saved === "object" && !Array.isArray(saved)
        ? Object.fromEntries(
            Object.entries(saved).filter(
              ([, value]) => typeof value === "string",
            ),
          )
        : {};
    } catch {
      return {};
    }
  });
  const [focused, setFocused] = useState(false);
  useEffect(() => {
    const refresh = () =>
      setFocused(document.visibilityState === "visible" && document.hasFocus());
    refresh();
    window.addEventListener("focus", refresh);
    window.addEventListener("blur", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      window.removeEventListener("blur", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, []);
  useEffect(() => {
    if (!viewing || !focused) return;
    const task = tasks.find((item) => item.id === selected);
    const result = task && completion(task);
    if (result)
      setViewed((previous) =>
        previous[selected] === result
          ? previous
          : { ...previous, [selected]: result },
      );
  }, [tasks, selected, viewing, focused]);
  useEffect(() => {
    try {
      localStorage.setItem(storageKey, JSON.stringify(viewed));
    } catch {
      // Read state still works for this session when storage is unavailable.
    }
  }, [viewed]);

  const renderTasks = (items: Task[]) =>
    items.map((task) => {
      const result = completion(task);
      const unread = result !== null && viewed[task.id] !== result;
      const blocked = !task.archived && (
        working(task) || task.status === "needsApproval" || task.approvals.length > 0
      );
      const action = task.archived ? "Restore" : "Archive";
      return (
        <span className={`task-row${onArchive ? " has-archive-action" : ""}`} key={task.id}>
          <button
            className="task-card"
            aria-current={selected === task.id ? "page" : undefined}
            onClick={() => select(task.id)}
          >
            <span className="task-card-title">{task.title}</span>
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
                  {labels[task.status]}
                </>
              )}
            </span>
            <span className="task-project" title={task.repoPath || "No project"}>
              {task.repoPath.split(/[\\/]/).filter(Boolean).at(-1) || task.repoPath || "No project"}
            </span>
            {!!task.repoPath && <span className="task-branch">
              {task.branch || "Preparing worktree"}
            </span>}
          </button>
          {onArchive && (
            <button
              type="button"
              className="task-archive-action"
              aria-label={`${action} thread: ${task.title}`}
              title={blocked ? "Stop or finish this thread and resolve approvals before archiving it." : `${action} thread`}
              disabled={blocked}
              onClick={() => onArchive(task.id, !task.archived)}
            >
              {task.archived ? <ArchiveRestore size={14} aria-hidden="true" /> : <Archive size={14} aria-hidden="true" />}
            </button>
          )}
        </span>
      );
    });
  const visibleTasks = tasks.filter((task) => Boolean(task.archived) === archivedView);
  const otherTasks = visibleTasks.filter((task) => !working(task));
  const workingTasks = visibleTasks.filter(working);

  return (
    <>
      {otherTasks.length > 0 && (
        <div className="task-list-top" role="group" aria-label="Other threads">
          {renderTasks(otherTasks)}
        </div>
      )}
      {workingTasks.length > 0 && (
        <div
          className="task-list-working"
          role="group"
          aria-label="Working threads"
        >
          {renderTasks(workingTasks)}
        </div>
      )}
    </>
  );
}
