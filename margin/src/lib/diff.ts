import type { Hunk } from "./types";

export type DiffView = "split" | "unified";

export type DiffLine = {
  kind: "context" | "added" | "removed";
  text: string;
  oldLine?: number;
  newLine?: number;
  noNewline?: boolean;
};

/** A side-by-side row: the old line on the left, the new line on the right. */
export type DiffPair = { before?: DiffLine; after?: DiffLine };

/** Numbers each line of a hunk on the side or sides it belongs to. */
export function diffLines(hunk: Hunk): DiffLine[] {
  const range = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(hunk.header);
  if (!range) return [];
  let oldLine = Number(range[1]);
  let newLine = Number(range[2]);
  const result: DiffLine[] = [];
  const body = hunk.diff.split("\n");
  if (body[0].startsWith("@@ ")) body.shift();
  if (body.at(-1) === "") body.pop();
  for (const line of body) {
    const text = line.slice(1);
    if (line.startsWith("\\ No newline")) {
      if (result.length) result[result.length - 1].noNewline = true;
    } else if (line.startsWith("+")) {
      result.push({ kind: "added", text, newLine: newLine++ });
    } else if (line.startsWith("-")) {
      result.push({ kind: "removed", text, oldLine: oldLine++ });
    } else if (line.startsWith(" ")) {
      result.push({ kind: "context", text, oldLine: oldLine++, newLine: newLine++ });
    }
  }
  return result;
}

/** Lines up each run of removed lines with the added lines that replace it. */
export function diffPairs(lines: DiffLine[]): DiffPair[] {
  const rows: DiffPair[] = [];
  for (let i = 0; i < lines.length;) {
    if (lines[i].kind === "context") {
      rows.push({ before: lines[i], after: lines[i] });
      i++;
      continue;
    }
    const before: DiffLine[] = [];
    const after: DiffLine[] = [];
    while (i < lines.length && lines[i].kind !== "context") {
      const line = lines[i++];
      if (line.kind === "removed") before.push(line);
      else after.push(line);
    }
    const count = Math.max(before.length, after.length);
    for (let j = 0; j < count; j++) rows.push({ before: before[j], after: after[j] });
  }
  return rows;
}

/** The header lines of a hunk that only changes file metadata, such as its mode. */
export function metadataLines(hunk: Hunk) {
  const gitHeader = /^(diff --git |index |--- |\+\+\+ )/;
  return hunk.diff.split("\n").filter((line) => line && !gitHeader.test(line));
}

const languages: Record<string, string> = {
  ts: "typescript",
  tsx: "typescript",
  js: "typescript",
  jsx: "typescript",
  mjs: "typescript",
  json: "json",
  py: "python",
  rs: "rust",
  sh: "bash",
  zsh: "bash",
  bash: "bash",
  html: "xml",
  xml: "xml",
  svg: "xml",
  vue: "xml",
};

/** The highlighting language for a file, from its extension. */
export function diffLanguage(path: string) {
  const extension = path.split(".").at(-1)!.toLowerCase();
  return languages[extension] ?? "plaintext";
}

const statuses: Record<string, string> = {
  M: "Modified",
  A: "Added",
  D: "Deleted",
  T: "Type changed",
};

export function fileStatus(status: string, untracked?: boolean) {
  return untracked ? "Untracked" : (statuses[status] ?? status);
}
