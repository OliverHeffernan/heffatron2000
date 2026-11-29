import { metadataLines, type DiffLine } from "../../lib/diff";
import type { Hunk } from "../../lib/types";

interface DiffHunkHeaderProps {
  hunk: Hunk;
  lines: DiffLine[];
  inBrief: boolean;
}

/** A hunk's range and changed-line count, or its metadata when it has no text lines. */
export function DiffHunkHeader({ hunk, lines, inBrief }: DiffHunkHeaderProps) {
  if (!lines.length) {
    return (
      <tr>
        <td colSpan={4} className="diff-metadata">
          {metadataLines(hunk).map((line, index) => (
            <div key={index}>{line}</div>
          ))}
        </td>
      </tr>
    );
  }
  const changed = lines.filter((line) => line.kind !== "context").length;
  return (
    <tr className="diff-range">
      <td colSpan={4}>
        {hunk.header}
        <span>
          {changed} changed lines
          {!inBrief && " · Not in change brief"}
        </span>
      </td>
    </tr>
  );
}
