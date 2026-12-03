import { useState } from "react";
import { useBranchComparison } from "../../hooks/useBranchComparison";
import { api, desktop } from "../../lib/api";
import type { DiffView } from "../../lib/diff";
import { errorText } from "../../lib/format";
import { useHarnessName } from "../../lib/harnesses";
import type { Task } from "../../lib/types";
import { DiffControls, type DiffSource } from "../diff/DiffControls";
import { GraphicalDiff } from "../diff/GraphicalDiff";
import { DiffUnavailable } from "./DiffUnavailable";

function liveCaption(pending: boolean, captured: string) {
  const kind = desktop ? "Live worktree inspection" : "Demo worktree comparison";
  const read = pending ? "reading…" : captured ? `read at ${captured}` : "not loaded";
  return `${kind} · ${read}. Not a saved diff or verification. Local and cached remote refs only; no fetch. Refresh to see subsequent changes.`;
}

function savedCaption(task: Task) {
  const saved = task.snapshots.at(-1);
  if (!saved) return "No saved diff yet.";
  const created = new Date(saved.createdAt).toLocaleString();
  const base = saved.baseCommit.slice(0, 12);
  return `Saved diff ${task.snapshots.length} · ${created} · base ${base}. Not live files.`;
}

/** The thread's changes, live against a branch or as of its latest saved diff. */
export function FullDiffPane({ task }: { task: Task }) {
  const agent = useHarnessName(task.harness);
  const [source, setSource] = useState<DiffSource>("live");
  const [view, setView] = useState<DiffView>("split");
  const [capturing, setCapturing] = useState(false);
  const [captureError, setCaptureError] = useState("");
  const live = source === "live";
  const comparison = useBranchComparison(task, live);
  if (!task.repoPath) return <DiffUnavailable />;
  const saved = task.snapshots.at(-1);
  const snapshot = live ? comparison.comparison : saved;
  // The saved thread arrives through the app's task updates once the capture finishes.
  async function capture() {
    setCapturing(true);
    setCaptureError("");
    try {
      await api.captureDiff(task.id);
    } catch (failure) {
      setCaptureError(errorText(failure));
    } finally {
      setCapturing(false);
    }
  }
  return (
    <div className="diff-pane pane-scroll">
      <DiffControls
        {...comparison}
        source={source}
        setSource={setSource}
        view={view}
        setView={setView}
        capture={() => void capture()}
        capturing={capturing}
      />
      <p className="caption">
        {live ? liveCaption(comparison.pending, comparison.captured) : savedCaption(task)}
      </p>
      {!live && saved?.stale && (
        <div className="banner warning">
          Files changed after this saved diff. Capture a new one when {agent} is idle.
        </div>
      )}
      {!live && captureError && (
        <div className="banner error" role="alert">
          {captureError}
        </div>
      )}
      {live && comparison.error && (
        <div className="banner error" role="alert">
          {comparison.error}
        </div>
      )}
      {snapshot && <GraphicalDiff snapshot={snapshot} view={view} />}
    </div>
  );
}
