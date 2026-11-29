import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { errorText } from "../lib/format";
import type { ProjectBranch } from "../lib/types";

export type CheckoutMode = "new" | "reuse";

/** The branches of the project at `path`, read shortly after it stops changing, and the
 *  chosen branch and checkout. `initialBranch` is preselected once, when it is found. */
export function useProjectBranches(path: string, noProject: boolean, initialBranch: string | null) {
  const [branches, setBranches] = useState<ProjectBranch[]>([]);
  const [branchRef, setBranchRef] = useState("");
  const [checkoutMode, setCheckoutMode] = useState<CheckoutMode>("new");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const initialChoice = useRef(initialBranch);
  useEffect(() => {
    let alive = true;
    setBranches([]);
    setBranchRef("");
    setCheckoutMode("new");
    setError("");
    setLoading(true);
    if (noProject) {
      setLoading(false);
      return;
    }
    const timer = window.setTimeout(() => {
      if (!path.trim()) {
        setLoading(false);
        return;
      }
      void api
        .listProjectBranches(path.trim())
        .then((result) => {
          if (!alive) return;
          setBranches(result);
          const wanted = result.find((branch) => branch.ref === initialChoice.current);
          initialChoice.current = null;
          if (wanted) {
            setBranchRef(wanted.ref);
            setCheckoutMode(wanted.checkoutPath ? "reuse" : "new");
          }
        })
        .catch((reason) => {
          if (alive) setError(errorText(reason));
        })
        .finally(() => {
          if (alive) setLoading(false);
        });
    }, 250);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [path, attempt, noProject]);
  return {
    branches,
    branchRef,
    setBranchRef,
    checkoutMode,
    setCheckoutMode,
    loading,
    error,
    retry: () => setAttempt((value) => value + 1),
  };
}
