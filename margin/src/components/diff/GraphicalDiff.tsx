import { diffLines, type DiffView } from "../../lib/diff";
import type { Snapshot } from "../../lib/types";
import { DiffFile } from "./DiffFile";
import "./GraphicalDiff.css";

/** Every changed file in a snapshot, shown side by side or unified. */
export function GraphicalDiff({ snapshot, view }: { snapshot: Snapshot; view: DiffView }) {
  if (!snapshot.files.length) {
    return <p className="diff-empty">No changes compared with this source.</p>;
  }
  return (
    <div className={`graphical-diff ${view}`} aria-label="File changes">
      {snapshot.files.map((file) => {
        const hunks = snapshot.hunks
          .filter((hunk) => hunk.file === file.path)
          .map((hunk) => ({ ...hunk, lines: diffLines(hunk) }));
        return (
          <DiffFile
            key={file.path}
            file={file}
            hunks={hunks}
            view={view}
            review={snapshot.review}
          />
        );
      })}
    </div>
  );
}
