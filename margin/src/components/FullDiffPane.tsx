import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { api, desktop } from "../lib/api";
import { SearchSelect } from "./SearchSelect";
import { useHarnessName } from "../lib/harnesses";
import { GraphicalDiff, type DiffView } from "./GraphicalDiff";
import type { Branch, Snapshot, Task } from "../lib/types";

export function initialComparisonRef(branches: Branch[], taskBranch: string): string {
  const other = branches.filter(branch => branch.ref !== `refs/heads/${taskBranch}` && branch.name !== taskBranch);
  const preferred = ["refs/remotes/origin/main", "refs/heads/main", "refs/remotes/origin/master", "refs/heads/master"];
  return preferred.map(ref => other.find(branch => branch.ref === ref)).find(Boolean)?.ref ?? other[0]?.ref ?? branches[0]?.ref ?? "";
}

export function FullDiffPane({ task }: { task: Task }) {
  const agent = useHarnessName(task.harness);
  const saved = task.snapshots.at(-1);
  const [branches, setBranches] = useState<Branch[]>([]);
  const [base, setBase] = useState("");
  const [refsLoaded, setRefsLoaded] = useState(false);
  const [branchError, setBranchError] = useState("");
  const [mode, setMode] = useState<"live" | "saved">("live");
  const [view, setView] = useState<DiffView>("split");
  const [comparison, setComparison] = useState<Snapshot>();
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [reload, setReload] = useState(0);
  const [captured, setCaptured] = useState("");
  useEffect(() => {
    if (!task.repoPath) return;
    let alive = true;
    setRefsLoaded(false);
    setBranchError("");
    void api.listBranches(task.id).then(result => {
      if (!alive) return;
      setBranches(result);
      setBase(current => current || initialComparisonRef(result, task.branch));
      setRefsLoaded(true);
    }).catch(reason => { if (alive) setBranchError(`Could not list branches: ${String(reason)}. Refresh to retry.`); });
    return () => { alive = false; };
  }, [task.id, task.repoPath, task.branch, reload]);
  useEffect(() => {
    if (!task.repoPath || mode !== "live") return;
    let alive = true;
    setComparison(undefined);
    setCaptured("");
    setPending(false);
    if (!refsLoaded) return;
    if (!branches.length) { setError("No local or cached remote branches are available. Create a branch or fetch refs in your own terminal, then refresh. heffatron2000 does not fetch automatically."); return; }
    if (!branches.some(branch => branch.ref === base)) { setError("The selected reference is no longer available. Choose a listed branch; the saved review is unchanged."); return; }
    setPending(true);
    setError("");
    void api.compareBranch(task.id, base).then(result => { if (alive) { setComparison(result); setCaptured(new Date().toLocaleTimeString()); } }).catch(reason => { if (alive) setError(reason instanceof Error ? reason.message : String(reason)); }).finally(() => { if (alive) setPending(false); });
    return () => { alive = false; };
  }, [task.id, task.repoPath, base, mode, refsLoaded, branches]);
  const snapshot = mode === "saved" ? saved : comparison;
  const covered = new Set(saved?.review?.steps.flatMap(step => step.hunkIds) ?? []);
  const unexplained = saved?.hunks.filter(hunk => !covered.has(hunk.id)) ?? [];
  if (!task.repoPath) return <div className="diff-pane pane-scroll empty">
    <h2>Full diff unavailable</h2>
    <p>No project is connected. Git comparisons require a project repository. Chat, files, and terminal remain available in this thread’s private scratch folder.</p>
  </div>;
  return <div className="diff-pane pane-scroll">
    <div className="diff-controls">
      <label>Source<select aria-label="Diff source" value={mode} onChange={event => setMode(event.target.value as "live" | "saved")}><option value="live">Worktree comparison</option><option value="saved">Latest saved review</option></select></label>
      {mode === "live" && <SearchSelect label="Compare against" disabled={!refsLoaded || !branches.length} value={refsLoaded && branches.length ? base : ""} options={refsLoaded ? branches.map(branch => ({ value: branch.ref, label: branch.name })) : []} onChange={setBase} placeholder={!refsLoaded ? branchError ? "Branch refs unavailable" : "Loading branch refs…" : !branches.length ? "No branch refs available" : "Search branches…"} />}
      {mode === "live" && <button disabled={pending} onClick={() => setReload(value => value + 1)}><RefreshCw size={12} />Refresh comparison</button>}
      <div className="diff-view-toggle" role="group" aria-label="Diff layout">
        <button aria-pressed={view === "split"} onClick={() => setView("split")}>Side by side</button>
        <button aria-pressed={view === "unified"} onClick={() => setView("unified")}>Unified</button>
      </div>
    </div>
    <p className="caption">{mode === "live" ? `${desktop ? "Live worktree inspection" : "Demo worktree comparison"} · ${pending ? "reading…" : captured ? `read at ${captured}` : "not loaded"}. Not a saved review or verification. Local and cached remote refs only; no fetch. Refresh to see subsequent changes.` : saved ? `Saved review ${task.snapshots.length} · ${new Date(saved.createdAt).toLocaleString()} · base ${saved.baseCommit.slice(0, 12)}. Not live files.` : "No saved review yet."}</p>
    {mode === "saved" && saved?.stale && <div className="banner warning">Files changed after this saved review. Capture a new review when {agent} is idle.</div>}
    {mode === "saved" && saved?.reviewError && <div className="banner error">Review generation failed: {saved.reviewError}. The patch is still available.</div>}
    {mode === "live" && (branchError || (refsLoaded && error)) && <div className="banner error" role="alert">{branchError || error}</div>}
    {snapshot && <>
      {mode === "saved" && <p className="caption">{unexplained.length} unexplained saved hunks · not covered by a change brief section. Untracked, binary, and omitted files also need attention.</p>}
      <GraphicalDiff snapshot={snapshot} view={view} />
    </>}
  </div>;
}
