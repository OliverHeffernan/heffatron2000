import { desktop } from "../../lib/api";
import type { Task } from "../../lib/types";

function origin(task: Task, agent: string) {
  if (!desktop) return "Demo · nothing executed";
  return task.repoPath
    ? `Local ${agent} CLI · task worktree`
    : `Local ${agent} CLI · scratch folder`;
}

/** Where the evidence came from, under the Evidence widget. */
export function WorkspaceFooter({ task, agent }: { task: Task; agent: string }) {
  return (
    <footer className="task-footer">
      <span>{origin(task, agent)} · Reading is not approval</span>
    </footer>
  );
}
