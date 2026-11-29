import { desktop } from "../../lib/api";
import type { Hunk } from "../../lib/types";

interface PatchProps {
  hunk: Hunk;
  /** Opens the current worktree file, not this saved snapshot. */
  open: (path: string) => void;
}

function lineKind(line: string) {
  if (line.startsWith("+") && !line.startsWith("+++")) return "addition";
  if (line.startsWith("-") && !line.startsWith("---")) return "deletion";
  return "context";
}

/** A saved diff excerpt, shown beside the brief section that explains it. */
export function Patch({ hunk, open }: PatchProps) {
  return (
    <section className="patch" aria-label={`Change in ${hunk.file}`}>
      <div className="patch-head">
        {desktop && (
          <button
            className="file-button"
            onClick={() => open(hunk.file)}
            title="Reveal current worktree file in Finder or Explorer (not this saved snapshot)"
          >
            {hunk.file} ↗
          </button>
        )}
        {!desktop && <span>{hunk.file}</span>}
        <span>{hunk.header}</span>
      </div>
      <pre tabIndex={0} aria-label={`Diff excerpt: ${hunk.file}`}>
        {hunk.diff.split("\n").map((line, index) => (
          <span key={index} className={`code-line ${lineKind(line)}`}>
            {line || " "}
          </span>
        ))}
      </pre>
    </section>
  );
}
