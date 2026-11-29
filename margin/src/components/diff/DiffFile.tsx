import { ChevronRight, FileCode2 } from "lucide-react";
import { diffLanguage, fileStatus, type DiffLine, type DiffView } from "../../lib/diff";
import type { ChangedFile, Hunk, Snapshot } from "../../lib/types";
import { DiffHunk } from "./DiffHunk";
import { DiffTableHead } from "./DiffTableHead";

interface DiffFileProps {
  file: ChangedFile;
  hunks: (Hunk & { lines: DiffLine[] })[];
  view: DiffView;
  review: Snapshot["review"];
}

function unavailableReason(file: ChangedFile, hunks: Hunk[]) {
  if (file.omitted) return "Content omitted: file or comparison size limit reached.";
  if (file.binary) return "Binary file changed. No text preview is available.";
  if (!hunks.length) return "No text hunks: empty file or file metadata changed.";
  return null;
}

/** A collapsible file in the diff: its path, status and line counts, then its hunks. */
export function DiffFile({ file, hunks, view, review }: DiffFileProps) {
  const allLines = hunks.flatMap((hunk) => hunk.lines);
  const added = allLines.filter((line) => line.kind === "added").length;
  const removed = allLines.filter((line) => line.kind === "removed").length;
  const language = diffLanguage(file.path);
  const unavailable = unavailableReason(file, hunks);
  const viewName = view === "split" ? "side-by-side" : "unified";
  const inBrief = (hunk: Hunk) =>
    !review || review.steps.some((step) => step.hunkIds.includes(hunk.id));
  return (
    <details className="diff-file" open>
      <summary>
        <ChevronRight className="diff-chevron" size={12} />
        <FileCode2 size={14} />
        <span className="diff-file-path">{file.path}</span>
        <span className="diff-file-status">{fileStatus(file.status, file.untracked)}</span>
        {!!added && <span className="diff-stat-added">+{added}</span>}
        {!!removed && <span className="diff-stat-removed">−{removed}</span>}
      </summary>
      {unavailable && <p className="diff-empty">{unavailable}</p>}
      {!unavailable && (
        <div
          className="diff-code-scroll"
          tabIndex={0}
          role="region"
          aria-label={`Changes in ${file.path}`}
        >
          <table className="diff-table" aria-label={`${file.path} ${viewName} diff`}>
            <DiffTableHead view={view} metadataOnly={!allLines.length} />
            {hunks.map((hunk) => (
              <DiffHunk
                key={hunk.id}
                hunk={hunk}
                lines={hunk.lines}
                view={view}
                language={language}
                inBrief={inBrief(hunk)}
              />
            ))}
          </table>
        </div>
      )}
    </details>
  );
}
