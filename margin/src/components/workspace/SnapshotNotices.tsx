import { CircleAlert } from "lucide-react";
import { time } from "../../lib/format";
import type { Snapshot } from "../../lib/types";

interface SnapshotNoticesProps {
  snapshot: Snapshot;
  /** How many reviews the thread has saved, this one included. */
  count: number;
  agent: string;
}

/** Which saved review this is, and whether it is stale or failed to generate. */
export function SnapshotNotices({ snapshot, count, agent }: SnapshotNoticesProps) {
  return (
    <>
      <p className="caption saved-identity">
        Saved review {count} · {time(snapshot.createdAt)} · base {snapshot.baseCommit.slice(0, 12)}{" "}
        · not live files
      </p>
      {snapshot.stale && (
        <div className="banner warning">
          <CircleAlert size={16} />
          <div>
            Files changed after this snapshot. This review is preserved, not current verification.
            <div className="caption">Refresh the review in Change brief when {agent} is idle.</div>
          </div>
        </div>
      )}
      {snapshot.reviewError && (
        <div className="banner error" role="alert">
          Review generation failed: {snapshot.reviewError}. The saved diff is still available.
          Refresh it in Change brief to retry.
        </div>
      )}
    </>
  );
}
