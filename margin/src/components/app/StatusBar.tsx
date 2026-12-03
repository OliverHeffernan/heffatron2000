import { ChevronRight, GitBranch } from "lucide-react";
import { statusText } from "../../lib/format";
import { useHarnessName } from "../../lib/harnesses";
import type { Task } from "../../lib/types";

function projectName(task: Task) {
  return task.repoPath.split(/[\\/]/).filter(Boolean).at(-1) || "No project";
}

/** The strip along the bottom of the window, as in JetBrains IDEs: the navigation mode and
 *  the selected thread's breadcrumbs on the left, its agent, model and status on the right. */
export function StatusBar({ mode, task }: { mode: string; task?: Task }) {
  const agent = useHarnessName(task?.harness);
  return (
    <footer className="status-bar">
      <span className="status-bar-mode" role="status" aria-label="Navigation mode">
        {mode.toUpperCase()}
      </span>
      {task && (
        <>
          <nav className="status-bar-crumbs" aria-label="Thread location">
            <span>{projectName(task)}</span>
            {task.branch && (
              <>
                <ChevronRight size={12} aria-hidden="true" />
                <span className="status-bar-branch">
                  <GitBranch size={12} aria-hidden="true" />
                  {task.branch}
                </span>
              </>
            )}
            <ChevronRight size={12} aria-hidden="true" />
            <span className="status-bar-title">{task.title}</span>
          </nav>
          <span className="status-bar-space" />
          <span>{agent}</span>
          <span>{task.model || "CLI default model"}</span>
          {task.effort && (
            <span className="status-bar-effort">
              {task.effort === "xhigh" ? "Extra high" : task.effort}
            </span>
          )}
          <span className={`status-bar-state ${task.status}`}>
            <span className="status-dot" />
            {statusText[task.status]}
          </span>
        </>
      )}
    </footer>
  );
}
