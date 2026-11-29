import { useEffect } from "react";
import { api } from "../lib/api";
import { errorText, working } from "../lib/format";
import type { Task } from "../lib/types";

/** Every six seconds while the window is visible, rechecks whether an idle thread's saved
 *  review and evidence still match its files. */
export function useTaskRefresh(
  task: Task | undefined,
  update: (task: Task) => void,
  setError: (error: string) => void,
) {
  useEffect(() => {
    if (!task || working(task) || task.approvals.length) return;
    let live = true;
    let inFlight = false;
    const interval = window.setInterval(() => {
      if (inFlight || document.visibilityState === "hidden") return;
      inFlight = true;
      void api
        .refreshTask(task.id)
        .then((result) => {
          if (live) update(result);
        })
        .catch((failure) => {
          if (live) setError(`Could not refresh task: ${errorText(failure)}`);
        })
        .finally(() => {
          inFlight = false;
        });
    }, 6000);
    return () => {
      live = false;
      window.clearInterval(interval);
    };
  }, [task?.id, task?.status, task?.approvals.length, update]);
}
