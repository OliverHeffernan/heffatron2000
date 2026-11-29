import type { DiffLine } from "../../lib/diff";
import { DiffLineContent } from "./DiffLineContent";

const signs = { added: "+", removed: "−", context: " " };

/** A unified row: both line numbers, the change sign, then the line. */
export function DiffUnifiedRow({ line, language }: { line: DiffLine; language: string }) {
  return (
    <tr className={line.kind}>
      <td className="diff-number">{line.oldLine}</td>
      <td className="diff-number">{line.newLine}</td>
      <td className="diff-sign" aria-label={line.kind}>
        {signs[line.kind]}
      </td>
      <td className="diff-code">
        <DiffLineContent line={line} language={language} />
      </td>
    </tr>
  );
}
