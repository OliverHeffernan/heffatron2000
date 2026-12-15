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

/** One file an agent's edit changed, as its "File changes" tool call reports it. */
export interface FileDiff {
  path: string;
  kind: "add" | "delete" | "update";
  /** The new path when the edit moved the file. */
  movedTo?: string;
  /** Each hunk's header and numbered lines. */
  hunks: { header: string; lines: DiffLine[] }[];
  added: number;
  removed: number;
}

/** A whole file as one hunk of added or removed lines: how agents report new and
 *  deleted files. */
function wholeFile(path: string, content: string, kind: "add" | "delete"): Hunk {
  const lines = content ? content.replace(/\n$/, "").split("\n") : [];
  const sign = kind === "add" ? "+" : "-";
  const header =
    kind === "add" ? `@@ -0,0 +1,${lines.length} @@` : `@@ -1,${lines.length} +0,0 @@`;
  return { id: path, file: path, header, diff: lines.map((line) => sign + line).join("\n") };
}

/** A unified diff split into hunks; text before the first hunk, such as `---` and `+++`
 *  headers, is dropped. */
function hunksOf(path: string, diff: string): Hunk[] {
  return diff
    .split(/^(?=@@ )/m)
    .filter((part) => part.startsWith("@@ "))
    .map((part, index) => ({
      id: `${path}:${index}`,
      file: path,
      header: part.split("\n")[0],
      diff: part,
    }));
}

/** The files a "File changes" tool call changed, from the agents' `[{path, kind, diff}]`
 *  JSON, or null when the text is in another form, such as an older saved message. */
export function fileDiffs(json: string): FileDiff[] | null {
  let changes: unknown;
  try {
    changes = JSON.parse(json);
  } catch {
    return null;
  }
  if (!Array.isArray(changes) || !changes.length) return null;
  const files: FileDiff[] = [];
  for (const change of changes) {
    if (typeof change?.path !== "string") return null;
    const path: string = change.path;
    const type = change.kind?.type;
    const kind = type === "add" || type === "delete" ? type : "update";
    const diff = typeof change.diff === "string" ? change.diff : "";
    // A new or deleted file's "diff" is its content, unless it came as a unified diff.
    const hunks =
      kind !== "update" && !/^@@ /m.test(diff) ? [wholeFile(path, diff, kind)] : hunksOf(path, diff);
    const numbered = hunks
      .map((hunk) => ({ header: hunk.header, lines: diffLines(hunk) }))
      .filter((hunk) => hunk.lines.length);
    const all = numbered.flatMap((hunk) => hunk.lines);
    files.push({
      path,
      kind,
      movedTo: typeof change.kind?.move_path === "string" ? change.kind.move_path : undefined,
      hunks: numbered,
      added: all.filter((line) => line.kind === "added").length,
      removed: all.filter((line) => line.kind === "removed").length,
    });
  }
  return files;
}
