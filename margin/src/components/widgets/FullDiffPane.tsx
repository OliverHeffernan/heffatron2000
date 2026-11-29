import { useState } from "react";
import { useBranchComparison } from "../../hooks/useBranchComparison";
import { desktop } from "../../lib/api";
import type { DiffView } from "../../lib/diff";
import { useHarnessName } from "../../lib/harnesses";
import type { Task } from "../../lib/types";
import { DiffControls, type DiffSource } from "../diff/DiffControls";
import { GraphicalDiff } from "../diff/GraphicalDiff";
import { DiffUnavailable } from "./DiffUnavailable";

function liveCaption(pending: boolean, captured: string) {
  const kind = desktop ? "Live worktree inspection" : "Demo worktree comparison";
  const read = pending ? "reading…" : captured ? `read at ${captured}` : "not loaded";
  return `${kind} · ${read}. Not a saved review or verification. Local and cached remote refs only; no fetch. Refresh to see subsequent changes.`;
}

function savedCaption(task: Task) {
  const saved = task.snapshots.at(-1);
  if (!saved) return "No saved review yet.";
  const created = new Date(saved.createdAt).toLocaleString();
  const base = saved.baseCommit.slice(0, 12);
  return `Saved review ${task.snapshots.length} · ${created} · base ${base}. Not live files.`;
}

/** The thread's changes, live against a branch or as of its latest saved review. */
export function FullDiffPane({ task }: { task: Task }) {
  const agent = useHarnessName(task.harness);
  const [source, setSource] = useState<DiffSource>("live");
  const [view, setView] = useState<DiffView>("split");
  const live = source === "live";
  const comparison = useBranchComparison(task, live);
  if (!task.repoPath) return <DiffUnavailable />;
  const saved = task.snapshots.at(-1);
  const snapshot = live ? comparison.comparison : saved;
  const covered = new Set(saved?.review?.steps.flatMap((step) => step.hunkIds));
  const unexplained = saved?.hunks.filter((hunk) => !covered.has(hunk.id)) ?? [];
  return (
    <div className="diff-pane pane-scroll">
      <DiffControls
        {...comparison}
        source={source}
        setSource={setSource}
        view={view}
        setView={setView}
      />
      <p className="caption">
        {live ? liveCaption(comparison.pending, comparison.captured) : savedCaption(task)}
      </p>
      {!live && saved?.stale && (
        <div className="banner warning">
          Files changed after this saved review. Capture a new review when {agent} is idle.
        </div>
      )}
      {!live && saved?.reviewError && (
        <div className="banner error">
          Review generation failed: {saved.reviewError}. The patch is still available.
        </div>
      )}
      {live && comparison.error && (
        <div className="banner error" role="alert">
          {comparison.error}
        </div>
      )}
      {snapshot && !live && (
        <p className="caption">
          {unexplained.length} unexplained saved hunks · not covered by a change brief section.
          Untracked, binary, and omitted files also need attention.
        </p>
      )}
      {snapshot && <GraphicalDiff snapshot={snapshot} view={view} />}
    </div>
  );
}
