import { desktop } from "../../lib/api";
import type { Task } from "../../lib/types";

interface WorkspaceFooterProps {
  task: Task;
  agent: string;
  /** Evidence links back to the brief; the brief links to Evidence. */
  evidence: boolean;
  toggle: () => void;
}

function origin(task: Task, agent: string) {
  if (!desktop) return "Demo · nothing executed";
  return task.repoPath
    ? `Local ${agent} CLI · task worktree`
    : `Local ${agent} CLI · scratch folder`;
}

/** Where the review came from, under the Change brief and Evidence widgets. */
export function WorkspaceFooter({ task, agent, evidence, toggle }: WorkspaceFooterProps) {
  return (
    <footer className="task-footer">
      <span>{origin(task, agent)} · Reading is not approval</span>
      <button className="text-button" onClick={toggle}>
        {evidence ? "Back to brief" : "Inspect evidence"}
      </button>
    </footer>
  );
}
