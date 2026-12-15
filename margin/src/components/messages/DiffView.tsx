import { FileMinus, FilePen, FilePlus } from "lucide-react";
import { diffLanguage, diffPairs, type DiffLine, type FileDiff } from "../../lib/diff";
import { Code } from "../Code";

export type DiffLayout = "inline" | "side-by-side";

const kindIcon = { add: FilePlus, delete: FileMinus, update: FilePen };

/** A diff line's number and highlighted text as table cells, or an empty side. */
function Cells({ line, number, language }: { line?: DiffLine; number?: number; language: string }) {
  if (!line) return <td className="diff-empty" colSpan={2} />;
  const marker = line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " ";
  return (
    <>
      <td className="diff-number">{number}</td>
      <td className={`diff-text ${line.kind}`}>
        <span className="diff-marker" aria-hidden="true">
          {marker}
        </span>
        <Code text={line.text} language={language} />
      </td>
    </>
  );
}

function Hunk({ header, columns }: { header: string; columns: number }) {
  return (
    <tr className="diff-hunk">
      <td colSpan={columns}>{header}</td>
    </tr>
  );
}

/** One file's hunks, inline or side by side. */
function FileTable({ file, layout }: { file: FileDiff; layout: DiffLayout }) {
  const language = diffLanguage(file.movedTo ?? file.path);
  const split = layout === "side-by-side";
  return (
    <table className={`diff-table ${split ? "split" : "inline"}`}>
      {split && (
        <colgroup>
          <col className="diff-number-column" />
          <col />
          <col className="diff-number-column" />
          <col />
        </colgroup>
      )}
      <tbody>
        {file.hunks.flatMap((hunk, index) => [
          <Hunk key={`h${index}`} header={hunk.header} columns={split ? 4 : 3} />,
          ...(split
            ? diffPairs(hunk.lines).map((pair, row) => (
                <tr key={`${index}:${row}`}>
                  <Cells line={pair.before} number={pair.before?.oldLine} language={language} />
                  <Cells line={pair.after} number={pair.after?.newLine} language={language} />
                </tr>
              ))
            : hunk.lines.map((line, row) => (
                <tr key={`${index}:${row}`} className={line.kind}>
                  <td className="diff-number">{line.oldLine}</td>
                  <Cells line={line} number={line.newLine} language={language} />
                </tr>
              ))),
        ])}
      </tbody>
    </table>
  );
}

/** The files an agent's edit changed, each as a highlighted diff, inline or side by side
 *  as heffatron.diff sets. */
export function DiffView({ files, layout }: { files: FileDiff[]; layout: DiffLayout }) {
  return (
    <div className="diff-files">
      {files.map((file, index) => {
        const Icon = kindIcon[file.kind];
        return (
          <section key={index} className="diff-file" aria-label={`Changes to ${file.path}`}>
            <header>
              <Icon size={13} aria-hidden="true" />
              <span className="diff-path" title={file.path}>
                {file.movedTo ? `${file.path} → ${file.movedTo}` : file.path}
              </span>
              <span className="diff-count added">+{file.added}</span>
              <span className="diff-count removed">−{file.removed}</span>
            </header>
            {file.hunks.length > 0 && (
              <div className="diff-body" tabIndex={0}>
                <FileTable file={file} layout={layout} />
              </div>
            )}
          </section>
        );
      })}
    </div>
  );
}
