import { CircleAlert } from "lucide-react";
import { time } from "../../lib/format";
import type { Snapshot } from "../../lib/types";

interface SnapshotNoticesProps {
  snapshot: Snapshot;
  /** How many diffs the thread has saved, this one included. */
  count: number;
  agent: string;
}

/** Which saved diff the evidence is linked to, and whether it is stale. */
export function SnapshotNotices({ snapshot, count, agent }: SnapshotNoticesProps) {
  return (
    <>
      <p className="caption saved-identity">
        Saved diff {count} · {time(snapshot.createdAt)} · base {snapshot.baseCommit.slice(0, 12)}{" "}
        · not live files
      </p>
      {snapshot.stale && (
        <div className="banner warning">
          <CircleAlert size={16} />
          <div>
            Files changed after this saved diff. It is preserved, not current verification.
            <div className="caption">
              Capture a new one in Full diff when {agent} is idle.
            </div>
          </div>
        </div>
      )}
    </>
  );
}
