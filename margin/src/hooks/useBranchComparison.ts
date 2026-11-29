import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { errorText } from "../lib/format";
import type { Branch, Snapshot, Task } from "../lib/types";

const preferredRefs = [
  "refs/remotes/origin/main",
  "refs/heads/main",
  "refs/remotes/origin/master",
  "refs/heads/master",
];

/** The branch to compare against first: main or master if present, never the thread's own. */
function initialComparisonRef(branches: Branch[], taskBranch: string): string {
  const isOwn = (branch: Branch) =>
    branch.ref === `refs/heads/${taskBranch}` || branch.name === taskBranch;
  const other = branches.filter((branch) => !isOwn(branch));
  const preferred = preferredRefs
    .map((ref) => other.find((branch) => branch.ref === ref))
    .find(Boolean);
  return preferred?.ref ?? other[0]?.ref ?? branches[0]?.ref ?? "";
}

const noBranches =
  "No local or cached remote branches are available. Create a branch or fetch refs in your own terminal, then refresh. heffatron2000 does not fetch automatically.";
const missingBranch =
  "The selected reference is no longer available. Choose a listed branch; the saved review is unchanged.";

/** The thread's branches, and its worktree compared live against the chosen one.
 *  Nothing is read while `live` is false. */
export function useBranchComparison(task: Task, live: boolean) {
  const [branches, setBranches] = useState<Branch[]>([]);
  const [base, setBase] = useState("");
  const [refsLoaded, setRefsLoaded] = useState(false);
  const [branchError, setBranchError] = useState("");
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
    void api
      .listBranches(task.id)
      .then((result) => {
        if (!alive) return;
        setBranches(result);
        setBase((current) => current || initialComparisonRef(result, task.branch));
        setRefsLoaded(true);
      })
      .catch((reason) => {
        if (alive) setBranchError(`Could not list branches: ${String(reason)}. Refresh to retry.`);
      });
    return () => {
      alive = false;
    };
  }, [task.id, task.repoPath, task.branch, reload]);
  useEffect(() => {
    if (!task.repoPath || !live) return;
    let alive = true;
    setComparison(undefined);
    setCaptured("");
    setPending(false);
    if (!refsLoaded) return;
    if (!branches.length) {
      setError(noBranches);
      return;
    }
    if (!branches.some((branch) => branch.ref === base)) {
      setError(missingBranch);
      return;
    }
    setPending(true);
    setError("");
    void api
      .compareBranch(task.id, base)
      .then((result) => {
        if (!alive) return;
        setComparison(result);
        setCaptured(new Date().toLocaleTimeString());
      })
      .catch((reason) => {
        if (alive) setError(errorText(reason));
      })
      .finally(() => {
        if (alive) setPending(false);
      });
    return () => {
      alive = false;
    };
  }, [task.id, task.repoPath, base, live, refsLoaded, branches]);
  return {
    branches,
    base,
    setBase,
    refsLoaded,
    comparison,
    captured,
    pending,
    /** The branch list failure, or else the comparison failure once branches loaded. */
    error: branchError || (refsLoaded ? error : ""),
    branchError,
    refresh: () => setReload((value) => value + 1),
  };
}
