import { useEffect, useRef } from "react";
import { ShieldAlert } from "lucide-react";
import type { Approval } from "../../lib/types";

interface ApprovalRequestProps {
  approval: Approval;
  pending: boolean;
  decide: (decision: "accept" | "decline") => void;
}

/** A command or file change the agent is waiting for permission to run. */
export function ApprovalRequest({ approval, pending, decide }: ApprovalRequestProps) {
  const root = useRef<HTMLElement>(null);
  // The chat does not follow new output, so bring the request into view when it arrives.
  useEffect(() => {
    root.current?.scrollIntoView({ block: "nearest" });
  }, []);
  return (
    <section className="approval" ref={root}>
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
