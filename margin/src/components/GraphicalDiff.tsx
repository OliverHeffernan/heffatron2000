import { ChevronRight, FileCode2 } from "lucide-react";
import { Code } from "./Code";
import type { Hunk, Snapshot } from "../lib/types";
import "./GraphicalDiff.css";

type Line = { kind: "context" | "added" | "removed"; text: string; oldLine?: number; newLine?: number; noNewline?: boolean };
export type DiffView = "split" | "unified";

function lines(hunk: Hunk): Line[] {
  const range = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(hunk.header);
  if (!range) return [];
  let oldLine = Number(range[1]), newLine = Number(range[2]);
  const result: Line[] = [];
  const body = hunk.diff.split("\n");
  if (body[0].startsWith("@@ ")) body.shift();
  if (body.at(-1) === "") body.pop();
  for (const line of body) {
    if (line.startsWith("\\ No newline")) { if (result.length) result[result.length - 1].noNewline = true; continue; }
    if (line.startsWith("+")) result.push({ kind: "added", text: line.slice(1), newLine: newLine++ });
    else if (line.startsWith("-")) result.push({ kind: "removed", text: line.slice(1), oldLine: oldLine++ });
    else if (line.startsWith(" ")) result.push({ kind: "context", text: line.slice(1), oldLine: oldLine++, newLine: newLine++ });
  }
  return result;
}

function pairs(lines: Line[]): { before?: Line; after?: Line }[] {
  const rows: { before?: Line; after?: Line }[] = [];
  for (let i = 0; i < lines.length;) {
    if (lines[i].kind === "context") { rows.push({ before: lines[i], after: lines[i] }); i++; continue; }
    const before: Line[] = [], after: Line[] = [];
    while (i < lines.length && lines[i].kind !== "context") {
      const line = lines[i++];
      (line.kind === "removed" ? before : after).push(line);
    }
    for (let j = 0; j < Math.max(before.length, after.length); j++) rows.push({ before: before[j], after: after[j] });
  }
  return rows;
}

function Content({ line, language }: { line?: Line; language: string }) {
  return line ? <><Code text={line.text || " "} language={language} />{line.noNewline && <span className="diff-no-newline">No newline at end of file</span>}</> : null;
}

const languages: Record<string, string> = { ts: "typescript", tsx: "typescript", js: "typescript", jsx: "typescript", mjs: "typescript", json: "json", py: "python", rs: "rust", sh: "bash", zsh: "bash", bash: "bash", html: "xml", xml: "xml", svg: "xml", vue: "xml" };
const statuses: Record<string, string> = { M: "Modified", A: "Added", D: "Deleted", T: "Type changed" };

export function GraphicalDiff({ snapshot, view }: { snapshot: Snapshot; view: DiffView }) {
  if (!snapshot.files.length) return <p className="diff-empty">No changes compared with this source.</p>;
  const files = snapshot.files.map(file => ({ ...file, hunks: snapshot.hunks.filter(hunk => hunk.file === file.path).map(hunk => ({ ...hunk, lines: lines(hunk) })) }));
  return <div className={`graphical-diff ${view}`} aria-label="File changes">
    {files.map(file => {
      const allLines = file.hunks.flatMap(hunk => hunk.lines);
      const added = allLines.filter(line => line.kind === "added").length;
      const removed = allLines.filter(line => line.kind === "removed").length;
      const language = languages[file.path.split(".").at(-1)!.toLowerCase()] ?? "plaintext";
      return <details className="diff-file" key={file.path} open>
        <summary><ChevronRight className="diff-chevron" size={12} /><FileCode2 size={14} /><span className="diff-file-path">{file.path}</span>
          <span className="diff-file-status">{file.untracked ? "Untracked" : statuses[file.status] ?? file.status}</span>
          {!!added && <span className="diff-stat-added">+{added}</span>}{!!removed && <span className="diff-stat-removed">−{removed}</span>}
        </summary>
        {file.binary || file.omitted || !file.hunks.length ? <p className="diff-empty">{file.omitted ? "Content omitted: file or comparison size limit reached." : file.binary ? "Binary file changed. No text preview is available." : "No text hunks: empty file or file metadata changed."}</p> :
          <div className="diff-code-scroll" tabIndex={0} role="region" aria-label={`Changes in ${file.path}`}>
            <table className="diff-table" aria-label={`${file.path} ${view === "split" ? "side-by-side" : "unified"} diff`}>
              <colgroup>{view === "split" ? <><col className="diff-number-col" /><col /><col className="diff-number-col" /><col /></> : <><col className="diff-number-col" /><col className="diff-number-col" /><col className="diff-sign-col" /><col /></>}</colgroup>
              <thead><tr>{!allLines.length ? <th colSpan={4} scope="colgroup">File metadata</th> : view === "split" ? <><th colSpan={2} scope="colgroup">Before</th><th colSpan={2} scope="colgroup">After</th></> : <><th scope="col">Old</th><th scope="col">New</th><th colSpan={2} scope="colgroup">Changes</th></>}</tr></thead>
              {file.hunks.map(hunk => <tbody key={hunk.id}>
                {!hunk.lines.length ? <tr><td colSpan={4} className="diff-metadata">{hunk.diff.split("\n").filter(line => line && !/^(diff --git |index |--- |\+\+\+ )/.test(line)).map((line, index) => <div key={index}>{line}</div>)}</td></tr> : <tr className="diff-range"><td colSpan={4}>{hunk.header}<span>{hunk.lines.filter(line => line.kind !== "context").length} changed lines{snapshot.review && !snapshot.review.steps.some(step => step.hunkIds.includes(hunk.id)) && " · Not in change brief"}</span></td></tr>}
                {view === "split" ? pairs(hunk.lines).map(({ before, after }, index) => <tr key={index}>
                  <td className={`diff-number ${before?.kind ?? "blank"}`}>{before?.oldLine}</td><td className={`diff-code ${before?.kind ?? "blank"}`}><Content line={before} language={language} /></td>
                  <td className={`diff-number after ${after?.kind ?? "blank"}`}>{after?.newLine}</td><td className={`diff-code ${after?.kind ?? "blank"}`}><Content line={after} language={language} /></td>
                </tr>) : hunk.lines.map((line, index) => <tr key={index} className={line.kind}>
                  <td className="diff-number">{line.oldLine}</td><td className="diff-number">{line.newLine}</td><td className="diff-sign" aria-label={line.kind}>{line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " "}</td><td className="diff-code"><Content line={line} language={language} /></td>
                </tr>)}
              </tbody>)}
            </table>
          </div>}
      </details>;
    })}
  </div>;
}
