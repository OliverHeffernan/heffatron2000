import { Terminal } from "lucide-react";
import type { Snapshot, Task } from "../lib/types";

/** Execution facts come exclusively from the host's Evidence records. */
export function EvidencePanel({
  task,
  snapshot,
  demo,
}: {
  task: Task;
  snapshot?: Snapshot;
  demo: boolean;
}) {
  const linked = task.evidence.filter(
    (item) => item.snapshotId === snapshot?.id,
  );
  const date = (value: string) => new Date(value).toLocaleString();
  return (
    <>
      <h2>Evidence, not assurances.</h2>
      <p className="muted">
        Exit codes and output are recorded by the host, never inferred from an
        explanation.
        {demo && " All results below are simulated examples. No commands ran."}
      </p>
      {(!snapshot || !linked.length) && (
        <div className="banner warning">
          <Terminal size={16} />
          {snapshot
            ? "Not run — no execution is linked to this snapshot. An explanation is not proof."
            : task.evidence.length
              ? "No snapshot yet. These executions are not verification of a saved review."
              : "Not run — no execution has been recorded for this task."}
        </div>
      )}
      {task.evidence.map((evidence) => {
        const different = !!snapshot && evidence.snapshotId !== snapshot.id;
        const stale = evidence.stale || different || snapshot?.stale;
        const outcome =
          evidence.finishedAt === null
            ? evidence.exitCode === null
              ? "Running / unfinished"
              : `Exit ${evidence.exitCode} · finish not recorded`
            : evidence.exitCode === null
              ? "No exit code recorded"
              : evidence.exitCode === 0
                ? "Passed · exit 0"
                : `Failed · exit ${evidence.exitCode}`;
        return (
          <details
            className="evidence-item"
            key={evidence.id}
            open={evidence.exitCode !== null && evidence.exitCode !== 0}
          >
            <summary>
              <span>
                <code>{evidence.command}</code>
                <span className="caption">{evidence.cwd}</span>
              </span>
              <span
                className={
                  stale || evidence.exitCode !== 0 || !evidence.finishedAt
                    ? "warning-text"
                    : "success-text"
                }
              >
                {demo && "Simulated · "}
                {outcome}
                {stale ? " · stale / other revision" : ""}
              </span>
            </summary>
            <dl>
              <dt>Snapshot</dt>
              <dd>
                {evidence.snapshotId ?? "Not linked"}
                {different ? " (not the selected snapshot)" : ""}
              </dd>
              <dt>Started</dt>
              <dd>{date(evidence.startedAt)}</dd>
              <dt>Finished</dt>
              <dd>
                {evidence.finishedAt
                  ? date(evidence.finishedAt)
                  : "Not recorded"}
              </dd>
            </dl>
            <pre className="output" tabIndex={0}>
              {evidence.output || "No output recorded."}
            </pre>
          </details>
        );
      })}
      <div className="not-run">
        <Terminal size={16} />
        <div>
          <strong>Other checks: not recorded</strong>
          <p>
            heffatron2000 only knows about the executions listed above. Missing
            integration tests, manual checks, and platform coverage are not
            passes.
          </p>
        </div>
      </div>
    </>
  );
}
