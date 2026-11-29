import type { Hunk, ReviewStep } from "../../lib/types";
import { RichText } from "../markdown/RichText";
import { Patch } from "./Patch";

interface BriefSectionProps {
  section: ReviewStep;
  hunks: Hunk[];
  open: (path: string) => void;
}

/** One part of the change: its explanation, the saved diff excerpts it covers, and its risks. */
export function BriefSection({ section, hunks, open }: BriefSectionProps) {
  const covered = section.hunkIds.flatMap((id) => hunks.filter((hunk) => hunk.id === id));
  return (
    <article className="brief-section">
      <h3>{section.title}</h3>
      <RichText text={section.explanation} />
      {covered.map((hunk) => (
        <Patch key={hunk.id} hunk={hunk} open={open} />
      ))}
      {section.risks.length > 0 && (
        <aside className="risks">
          <span className="eyebrow">Keep in mind</span>
          {section.risks.map((risk, index) => (
            <RichText text={risk} key={index} />
          ))}
        </aside>
      )}
    </article>
  );
}
