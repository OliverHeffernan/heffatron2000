import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FullDiffPane, initialComparisonRef } from "./FullDiffPane";
import { GraphicalDiff } from "./GraphicalDiff";
import { resetDemo } from "./demo";
import type { Branch, Snapshot } from "./types";

const branch = (ref: string): Branch => ({ ref, name: ref.replace(/^refs\/(heads|remotes)\//, "") });
describe("initial worktree comparison reference", () => {
  it("prefers cached origin/main, then main, rather than the task branch", () => {
    const refs = [branch("refs/heads/margin/task"), branch("refs/heads/main"), branch("refs/remotes/origin/main")];
    expect(initialComparisonRef(refs, "margin/task")).toBe("refs/remotes/origin/main");
    expect(initialComparisonRef(refs.slice(0, 2), "margin/task")).toBe("refs/heads/main");
  });
  it("uses another listed branch when main is the current task branch", () => {
    expect(initialComparisonRef([branch("refs/heads/main"), branch("refs/heads/release")], "main")).toBe("refs/heads/release");
  });
  it("handles a lone branch and empty repositories without inventing HEAD or a SHA", () => {
    expect(initialComparisonRef([branch("refs/heads/margin/task")], "margin/task")).toBe("refs/heads/margin/task");
    expect(initialComparisonRef([], "margin/task")).toBe("");
  });
  it("retains the fully qualified cached remote reference, not just its searchable name", () => {
    const refs = [branch("refs/remotes/upstream/release"), branch("refs/heads/margin/task")];
    expect(initialComparisonRef(refs, "margin/task")).toBe("refs/remotes/upstream/release");
  });
});

describe("worktree comparison controls", () => {
  it("explains why no-project threads have no diff and offers no Git controls", () => {
    const task = { ...resetDemo("review").tasks[0], repoPath: "", branch: "", snapshots: [] };
    const html = renderToStaticMarkup(createElement(FullDiffPane, { task }));
    expect(html).toContain("Full diff unavailable");
    expect(html).toContain("Git comparisons require a project repository");
    expect(html).toContain("Chat, files, and terminal remain available");
    expect(html).not.toContain("Compare against");
    expect(html).not.toContain("Refresh comparison");
    expect(html).not.toContain("Diff source");
  });

  it("starts with the searchable branch trigger disabled while refs load and keeps refresh available", () => {
    const html = renderToStaticMarkup(createElement(FullDiffPane, { task: resetDemo("review").tasks[0] }));
    expect(html).toContain(">Compare against</span>");
    expect(html).toMatch(/aria-haspopup="listbox" aria-expanded="false" disabled=""/);
    expect(html).toContain("Loading branch refs…");
    expect(html).toContain("Refresh comparison</button>");
    expect(html).toContain("Local and cached remote refs only; no fetch.");
    expect(html).toContain("Latest saved review</option>");
  });
});

describe("graphical file diffs", () => {
  const snapshot = (): Snapshot => ({
    ...resetDemo("review").tasks[0].snapshots[0],
    files: [{ path: "notes.txt", status: "M", binary: false, omitted: false, untracked: false }],
    hunks: [
      { id: "replace", file: "notes.txt", header: "@@ -4,3 +9,4 @@", diff: "@@ -4,3 +9,4 @@\n keep\n-old\n+first\n+second\n tail\n" },
      { id: "remove", file: "notes.txt", header: "@@ -30 +36,0 @@", diff: "@@ -30 +36,0 @@\n-last\n\\ No newline at end of file\n" },
    ],
  });
  // Read the displayed table cells, independently of the line parsing implementation.
  const rows = (html: string) => [...html.matchAll(/<tr[^>]*>([\s\S]*?)<\/tr>/g)]
    .filter(row => !row[1].includes("colSpan=") && row[1].includes("<td"))
    .map(row => [...row[1].matchAll(/<td[^>]*>([\s\S]*?)<\/td>/g)].map(cell => cell[1].replace(/<[^>]*>/g, "")));

  it("aligns unequal replacements and keeps old/new line numbers independent across hunks", () => {
    const html = renderToStaticMarkup(createElement(GraphicalDiff, { snapshot: snapshot(), view: "split" }));
    expect(rows(html)).toEqual([
      ["4", "keep", "9", "keep"],
      ["5", "old", "10", "first"],
      ["", "", "11", "second"],
      ["6", "tail", "12", "tail"],
      ["30", "lastNo newline at end of file", "", ""],
    ]);
    expect(html).toContain('class="diff-stat-added">+2');
    expect(html).toContain('class="diff-stat-removed">−2');
    expect(html).not.toContain("diff --git");
  });

  it("shows additions only on the new side and deletions only on the old side in unified view", () => {
    expect(rows(renderToStaticMarkup(createElement(GraphicalDiff, { snapshot: snapshot(), view: "unified" })))).toEqual([
      ["4", "9", " ", "keep"],
      ["5", "", "−", "old"],
      ["", "10", "+", "first"],
      ["", "11", "+", "second"],
      ["6", "12", " ", "tail"],
      ["30", "", "−", "lastNo newline at end of file"],
    ]);
  });

  it("retains binary, omitted, empty and metadata-only files without inventing text changes", () => {
    const value = snapshot();
    value.files = [
      { path: "image.png", status: "M", binary: true, omitted: false, untracked: false },
      { path: "large.txt", status: "A", binary: false, omitted: true, untracked: true },
      { path: "empty.txt", status: "A", binary: false, omitted: false, untracked: false },
      { path: "run.sh", status: "M", binary: false, omitted: false, untracked: false },
    ];
    value.hunks = [{ id: "mode", file: "run.sh", header: "diff --git a/run.sh b/run.sh", diff: "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n" }];
    const html = renderToStaticMarkup(createElement(GraphicalDiff, { snapshot: value, view: "split" }));
    for (const file of value.files) expect(html).toContain(file.path);
    expect(html).toContain("Binary file changed.");
    expect(html).toContain("Content omitted:");
    expect(html).toContain("No text hunks:");
    expect(html).toContain("old mode 100644");
    expect(html).toContain("new mode 100755");
    expect(html).not.toContain("diff-stat-added");
    expect(html).not.toContain("diff-stat-removed");
    expect(renderToStaticMarkup(createElement(GraphicalDiff, { snapshot: { ...value, files: [], hunks: [] }, view: "split" }))).toContain("No changes compared with this source.");
  });

  it("highlights known file types without interpreting source markup as HTML", () => {
    const value = snapshot();
    value.files[0].path = "view.html";
    value.hunks = [{ id: "html", file: "view.html", header: "@@ -0,0 +1 @@", diff: '+<img src="x" onerror="alert(1)">\n' }];
    const html = renderToStaticMarkup(createElement(GraphicalDiff, { snapshot: value, view: "split" }));
    expect(html).toContain("hljs-tag");
    expect(html).toContain("&lt;");
    expect(html).not.toContain("<img");
    expect(rows(html)[0].slice(0, 3)).toEqual(["", "", "1"]);
  });
});
