import { api } from "../../lib/api";
import type { Approval } from "../../lib/types";

interface SubThreadApprovalProps {
  taskId: string;
  approval: Approval;
  /** Runs the decision and reports a failure in the sub-thread. */
  act: (action: () => Promise<unknown>) => void;
}

/** A command or file change a sub-thread is waiting for permission to run. */
export function SubThreadApproval({ taskId, approval, act }: SubThreadApprovalProps) {
  const decide = (decision: "accept" | "decline") =>
    act(() => api.approve(taskId, approval.id, decision));
  return (
    <section className="sub-thread-approval">
      <p>{approval.reason}</p>
      <pre>{approval.command}</pre>
      <div className="row">
        <button className="primary" onClick={() => decide("accept")}>
          Accept
        </button>
        <button onClick={() => decide("decline")}>Decline</button>
      </div>
    </section>
  );
}
