import { ShieldAlert } from "lucide-react";
import type { Approval } from "../../lib/types";

interface ApprovalRequestProps {
  approval: Approval;
  pending: boolean;
  decide: (decision: "accept" | "decline") => void;
}

/** A command or file change the agent is waiting for permission to run. */
export function ApprovalRequest({ approval, pending, decide }: ApprovalRequestProps) {
  return (
    <section className="approval">
      <h3>
        <ShieldAlert size={17} />
        Permission requested · {approval.method}
      </h3>
      <p>{approval.reason}</p>
      <pre>{approval.command}</pre>
      <div className="caption">Working directory: {approval.cwd}</div>
      <pre className="approval-details">{approval.details}</pre>
      <div className="row">
        <button className="primary" disabled={pending} onClick={() => decide("accept")}>
          Accept this request
        </button>
        <button disabled={pending} onClick={() => decide("decline")}>
          Decline
        </button>
      </div>
    </section>
  );
}
