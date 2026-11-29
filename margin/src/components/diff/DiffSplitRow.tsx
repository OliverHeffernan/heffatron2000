import type { DiffPair } from "../../lib/diff";
import { DiffLineContent } from "./DiffLineContent";

/** A side-by-side row: the old line on the left and the new line on the right. */
export function DiffSplitRow({ pair, language }: { pair: DiffPair; language: string }) {
  const { before, after } = pair;
  const beforeKind = before?.kind ?? "blank";
  const afterKind = after?.kind ?? "blank";
  return (
    <tr>
      <td className={`diff-number ${beforeKind}`}>{before?.oldLine}</td>
      <td className={`diff-code ${beforeKind}`}>
        <DiffLineContent line={before} language={language} />
      </td>
      <td className={`diff-number after ${afterKind}`}>{after?.newLine}</td>
      <td className={`diff-code ${afterKind}`}>
        <DiffLineContent line={after} language={language} />
      </td>
    </tr>
  );
}
