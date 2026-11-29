import type { Snapshot } from "../../lib/types";
import { RichText } from "../markdown/RichText";
import { BriefSection } from "./BriefSection";
import { Limitations } from "./Limitations";

interface ChangeBriefProps {
  snapshot: Snapshot;
  open: (path: string) => void;
  showDiff: () => void;
}

/** The saved explanation of a change, section by section, with how much of the diff it covers. */
export function ChangeBrief({ snapshot, open, showDiff }: ChangeBriefProps) {
  const sections = snapshot.review?.steps ?? [];
  const covered = new Set(sections.flatMap((section) => section.hunkIds));
  const unexplained = snapshot.hunks.filter((hunk) => !covered.has(hunk.id));
  const changed = snapshot.files.length > 0 || snapshot.hunks.length > 0;
  return (
    <>
      <div className="row between section-heading">
        <span className="eyebrow">The change, in context</span>
      </div>
      {snapshot.review && (
        <div className="brief-intro">
          <RichText text={snapshot.review.summary} />
        </div>
      )}
      {!snapshot.review && (
        <div className="empty compact">
          <h2>{changed ? "The patch is saved. No review yet." : "No changes in this snapshot."}</h2>
          <p>
            {changed
              ? "You can inspect the full diff and evidence, or capture again to generate the change brief."
              : "There is nothing to explain. Continue the task to make a change."}
          </p>
        </div>
      )}
      <div className="brief-map">
        {sections.map((section) => (
          <BriefSection key={section.id} section={section} hunks={snapshot.hunks} open={open} />
        ))}
      </div>
      <div className="coverage">
        {snapshot.files.length} files · {snapshot.hunks.length} hunks ·{" "}
        {unexplained.length ? `${unexplained.length} unexplained` : "all saved hunks mapped"}
        <button className="text-button" onClick={showDiff}>
          Inspect full patch
        </button>
      </div>
      {snapshot.review && <Limitations snapshot={snapshot} />}
    </>
  );
}
