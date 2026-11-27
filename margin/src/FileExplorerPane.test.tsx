import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { FileExplorerPane, sortFileEntries } from "./FileExplorerPane";
import type { FileEntry } from "./types";

vi.mock("./api", () => ({ api: {} }));

describe("file explorer navigation", () => {
  it("sorts directories before files naturally without mutating API results", () => {
    const entries: FileEntry[] = [
      { name: "file10.ts", path: "file10.ts", directory: false },
      { name: "zoo", path: "zoo", directory: true },
      { name: "file2.ts", path: "file2.ts", directory: false },
      { name: "Alpha", path: "Alpha", directory: true },
    ];
    const original = structuredClone(entries);
    expect(sortFileEntries(entries).map(entry => entry.name)).toEqual(["Alpha", "zoo", "file2.ts", "file10.ts"]);
    expect(entries).toEqual(original);
  });

  it("shows a lazy file tree with refresh but no embedded file viewer", () => {
    const client = { listFiles: vi.fn() };
    const html = renderToStaticMarkup(<FileExplorerPane task={{ id: "task" }} client={client} openFile={() => {}} />);
    expect(html).toContain('aria-label="Worktree files"');
    expect(html).toContain('aria-label="Refresh files"');
    expect(html).toContain("Loading files…");
    expect(html).not.toContain("Read-only");
    expect(html).not.toContain("File contents");
    expect(html).not.toContain("<pre");
  });
});
