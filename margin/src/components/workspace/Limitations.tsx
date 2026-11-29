import type { Snapshot } from "../../lib/types";
import { RichText } from "../markdown/RichText";

/** What the saved review says it could not establish, if anything. */
export function Limitations({ snapshot }: { snapshot: Snapshot }) {
  const limitations = snapshot.review?.limitations ?? [];
  if (!limitations.length) return null;
  return (
    <aside className="limitations">
      <h3>What this review does not establish</h3>
      {limitations.map((item, index) => (
        <RichText text={item} key={index} />
      ))}
    </aside>
  );
}
