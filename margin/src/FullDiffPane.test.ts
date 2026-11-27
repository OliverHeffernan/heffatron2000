import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FullDiffPane, initialComparisonRef } from "./FullDiffPane";
import { resetDemo } from "./demo";
import type { Branch } from "./types";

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
