import { Code } from "../Code";
import type { DiffLine } from "../../lib/diff";

/** One highlighted line of a diff, or nothing for the blank side of a split row. */
export function DiffLineContent({ line, language }: { line?: DiffLine; language: string }) {
  if (!line) return null;
  return (
    <>
      <Code text={line.text || " "} language={language} />
      {line.noNewline && <span className="diff-no-newline">No newline at end of file</span>}
    </>
  );
}
