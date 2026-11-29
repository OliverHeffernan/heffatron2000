import { diffPairs, type DiffLine, type DiffView } from "../../lib/diff";
import type { Hunk } from "../../lib/types";
import { DiffHunkHeader } from "./DiffHunkHeader";
import { DiffSplitRow } from "./DiffSplitRow";
import { DiffUnifiedRow } from "./DiffUnifiedRow";

interface DiffHunkProps {
  hunk: Hunk;
  lines: DiffLine[];
  view: DiffView;
  language: string;
  /** False when the snapshot has a change brief that skips this hunk. */
  inBrief: boolean;
}

/** One hunk of a file's diff table: its range header, then its lines. */
export function DiffHunk({ hunk, lines, view, language, inBrief }: DiffHunkProps) {
  return (
    <tbody>
      <DiffHunkHeader hunk={hunk} lines={lines} inBrief={inBrief} />
      {view === "split"
        ? diffPairs(lines).map((pair, index) => (
            <DiffSplitRow key={index} pair={pair} language={language} />
          ))
        : lines.map((line, index) => (
            <DiffUnifiedRow key={index} line={line} language={language} />
          ))}
    </tbody>
  );
}
