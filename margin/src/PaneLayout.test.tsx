import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { changeWidget, closePane, closeWidget, emptyTabWidget, layoutRegions, migrateLayout, movePane, moveTab, openEditorTab, openEmptyTab, PaneLayout, replacePane, splitTab, validLayout, type Layout, type Pane, type Widget } from "./PaneLayout";

const chat: Pane = { id: "chat", tabs: [{ id: "draft", widget: "conversation" }, { id: "shell", widget: "terminal" }, { id: "brief", widget: "brief" }], activeTab: "shell" };
const diff: Pane = { id: "diff", tabs: [{ id: "patch", widget: "diff" }], activeTab: "patch" };
const evidence: Pane = { id: "evidence", tabs: [{ id: "proof", widget: "evidence" }], activeTab: "proof" };
const layout: Layout = { id: "root", axis: "horizontal", ratio: .5, first: chat, second: { id: "nested", axis: "vertical", ratio: .4, first: diff, second: evidence } };
const panes = (root: Layout) => layoutRegions(root).map(region => region.node).filter((node): node is Pane => "tabs" in node);
const pane = (root: Layout, id: string) => panes(root).find(node => node.id === id)!;
const ids = (root: Layout, id: string) => pane(root, id).tabs.map(item => item.id);
function markup(saved: unknown, taskId = "first") {
  vi.stubGlobal("localStorage", { getItem: (key: string) => key === `margin.layout.${taskId}` ? JSON.stringify(saved) : null });
  return renderToStaticMarkup(<PaneLayout taskId={taskId} render={(widget, _change, id) => <p data-session={id}>{widget}</p>} />);
}

describe("persistent tabbed pane tree", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("restores nested tab groups and rejects corrupt or ambiguous identities", () => {
    expect(validLayout(JSON.parse(JSON.stringify(layout)))).toBe(true);
    expect(validLayout({ ...layout, ratio: 100 })).toBe(false);
    expect(validLayout({ ...chat, activeTab: "missing" })).toBe(false);
    expect(validLayout({ ...chat, tabs: [{ id: "bad", widget: "unknown" }] })).toBe(false);
    expect(validLayout({ ...layout, second: { ...diff, id: chat.id } })).toBe(false);
    expect(validLayout({ ...layout, second: { ...diff, tabs: [chat.tabs[0]], activeTab: "draft" } })).toBe(false);
    expect(validLayout(null)).toBe(true);
    expect(validLayout({ id: "empty", tabs: [], activeTab: null })).toBe(false);
  });

  it("migrates old single-widget leaves without changing their session IDs or split geometry", () => {
    const legacy = { id: "root", axis: "horizontal", ratio: .3, first: { id: "old-chat", widget: "conversation" }, second: { id: "old-terminal", widget: "terminal" } };
    const migrated = migrateLayout(legacy)!;
    expect(migrated).toEqual({ ...legacy, first: { id: "old-chat", tabs: [{ id: "old-chat", widget: "conversation" }], activeTab: "old-chat" }, second: { id: "old-terminal", tabs: [{ id: "old-terminal", widget: "terminal" }], activeTab: "old-terminal" } });
    expect(validLayout(migrated)).toBe(true);
    expect(migrateLayout(JSON.parse(JSON.stringify(migrated)))).toEqual(migrated);
    expect(markup(legacy)).toContain('data-session="old-terminal"');
  });

  it("changes only the selected nested pane", () => {
    const result = replacePane(layout, "diff", node => "tabs" in node ? { ...node, tabs: [{ ...node.tabs[0], widget: "evidence" }] } : node);
    expect(pane(result, "diff").tabs[0]).toEqual({ id: "patch", widget: "evidence" });
    expect(pane(layout, "diff")).toBe(diff);
  });

  it("tiles nested regions without changing leaf identities", () => {
    const regions = layoutRegions(layout).filter(region => "tabs" in region.node);
    expect(regions.map(({ node, x, y, width, height }) => [node.id, x, y, width, height])).toEqual([
      ["chat", 0, 0, 50, 100], ["diff", 50, 0, 50, 40], ["evidence", 50, 40, 50, 60],
    ]);
    expect(regions.reduce((area, region) => area + region.width * region.height, 0)).toBe(10000);
  });

  it("closes just one active widget, preserving other tabs, identities and pane geometry", () => {
    const result = closeWidget(layout, "chat", "shell");
    expect(ids(result, "chat")).toEqual(["draft", "brief"]);
    expect(pane(result, "chat").activeTab).toBe("brief");
    expect(pane(result, "chat").tabs[0]).toBe(chat.tabs[0]);
    expect(pane(result, "diff").tabs[0]).toBe(diff.tabs[0]);
    expect(layoutRegions(result).map(({ node, ...bounds }) => [node.id, bounds])).toEqual(layoutRegions(layout).map(({ node, ...bounds }) => [node.id, bounds]));
    expect(chat.tabs).toHaveLength(3);
  });

  it("keeps the current tab when closing a background widget and removes the final pane", () => {
    expect(pane(closeWidget(layout, "chat", "draft"), "chat").activeTab).toBe("shell");
    const final = closeWidget(diff, "diff", "patch");
    expect(final).toBeNull();
    expect(closeWidget(final, "diff", "patch")).toBeNull();
    expect(layoutRegions(final)).toEqual([]);
    const empty = markup(final);
    expect(empty).toContain('aria-label="Add widget"');
    expect(empty).not.toContain('<section');
    expect(empty).not.toContain('role="tabpanel"');
    expect(empty).not.toContain('data-session=');
    expect(empty).not.toContain("Empty pane");
  });

  it("collapses split ancestry on the last close and preserves the surviving pane sessions", () => {
    const result = closeWidget(layout, "diff", "patch");
    expect(result && "second" in result ? result.second : null).toBe(evidence);
    expect(panes(result)).toEqual([chat, evidence]);
    expect(closeWidget(result, "evidence", "proof")).toBe(chat);
    expect(closeWidget(layout, "chat", "missing")).toEqual(layout);
    expect(closeWidget(layout, "missing", "draft")).toEqual(layout);
  });

  it("prunes persisted empty leaves, including deeply nested and all-empty trees", () => {
    const empty = { id: "empty", tabs: [], activeTab: null };
    const partiallyEmpty = { ...layout, second: { id: "nested", axis: "vertical", ratio: .4, first: empty, second: evidence } };
    expect(migrateLayout(partiallyEmpty)).toEqual({ ...layout, second: evidence });
    const survivor = migrateLayout({ ...layout, first: empty, second: diff });
    expect(survivor).toEqual(diff);
    const allEmpty = { ...layout, first: empty, second: { ...empty, id: "other-empty" } };
    for (const saved of [null, empty, allEmpty]) {
      expect(migrateLayout(saved)).toBeNull();
      expect(markup(saved)).not.toContain('<section');
      expect(markup(saved)).toContain('aria-label="Add widget"');
      expect(markup(saved)).not.toContain('data-session=');
    }
    expect(markup(partiallyEmpty)).toContain('data-session="proof"');
    expect(markup(partiallyEmpty)).not.toContain("Empty pane");
    // Invalid content is not mistaken for an intentionally empty saved workspace.
    expect(markup({ ...allEmpty, ratio: 10 })).toContain('data-session=');
    expect(markup({ ...allEmpty, second: { ...diff, activeTab: "missing" } })).toContain('>conversation</p>');
    vi.stubGlobal("localStorage", { getItem: () => null });
    expect(renderToStaticMarkup(<PaneLayout taskId="new" render={widget => widget} />)).toContain('>conversation</div>');
  });

  it("reorders tabs forward, backward and at the end without replacing widget identities", () => {
    let result = moveTab(layout, "brief", "chat", "draft");
    expect(ids(result, "chat")).toEqual(["brief", "draft", "shell"]);
    result = moveTab(result, "brief", "chat");
    expect(ids(result, "chat")).toEqual(["draft", "shell", "brief"]);
    result = moveTab(result, "draft", "chat", "brief");
    expect(ids(result, "chat")).toEqual(["shell", "draft", "brief"]);
    expect(pane(result, "chat").tabs.find(item => item.id === "draft")).toBe(chat.tabs[0]);
    expect(pane(result, "chat").activeTab).toBe("draft");
    expect(moveTab(result, "draft", "chat", "draft")).toBe(result);
  });

  it("moves tabs between nested panes, selects the moved tab and retains all session objects", () => {
    const result = moveTab(layout, "shell", "diff", "patch");
    expect(ids(result, "chat")).toEqual(["draft", "brief"]);
    expect(ids(result, "diff")).toEqual(["shell", "patch"]);
    expect(pane(result, "chat").activeTab).toBe("brief");
    expect(pane(result, "diff").activeTab).toBe("shell");
    for (const item of panes(layout).flatMap(node => node.tabs)) {
      expect(panes(result).flatMap(node => node.tabs).find(candidate => candidate.id === item.id)).toBe(item);
    }
    expect(validLayout(JSON.parse(JSON.stringify(result)))).toBe(true);
  });

  it("removes the source and promotes its sibling when the last tab moves away", () => {
    const moved = moveTab(layout, "patch", "chat");
    expect(pane(moved, "diff")).toBeUndefined();
    expect(moved && "second" in moved ? moved.second : null).toBe(evidence);
    expect(pane(moved, "chat").tabs.at(-1)).toBe(diff.tabs[0]);
    expect(moveTab(moved, "shell", "diff")).toBe(moved);
    const collapsed = moveTab(moved, "proof", "chat");
    expect(panes(collapsed)).toHaveLength(1);
    expect(ids(collapsed, "chat")).toEqual(["draft", "shell", "brief", "patch", "proof"]);
    expect(layoutRegions(collapsed)[0]).toMatchObject({ x: 0, y: 0, width: 100, height: 100 });
    expect(moveTab(layout, "missing", "chat")).toBe(layout);
    expect(moveTab(layout, "shell", "missing")).toBe(layout);
    expect(moveTab(diff, "patch", "diff")).toEqual(diff);
    expect(moveTab(null, "patch", "diff")).toBeNull();
  });

  it("moves whole pane groups by swapping positions, preserving selection and all widget objects", () => {
    const result = movePane(layout, "chat", "evidence");
    expect(layoutRegions(result).filter(region => "tabs" in region.node).map(region => [region.node.id, region.x, region.y])).toEqual([["evidence", 0, 0], ["diff", 50, 0], ["chat", 50, 40]]);
    expect(pane(result, "chat")).toBe(chat);
    expect(pane(result, "evidence")).toBe(evidence);
    expect(validLayout(result)).toBe(true);
    expect(movePane(result, "chat", "chat")).toBe(result);
    expect(movePane(result, "chat", "root")).toBe(result);
  });

  it.each(["left", "right", "top", "bottom"] as const)("splits a tab onto the %s of its own pane without replacing sessions", edge => {
    const result = splitTab(layout, "shell", "chat", edge, "docked");
    expect(ids(result, "chat")).toEqual(["draft", "brief"]);
    expect(pane(result, "chat").activeTab).toBe("brief");
    expect(pane(result, "docked").tabs).toEqual([chat.tabs[1]]);
    const region = layoutRegions(result).find(({ node }) => node.id === "docked")!;
    expect([region.x, region.y, region.width, region.height]).toEqual({
      left: [0, 0, 25, 100], right: [25, 0, 25, 100],
      top: [0, 0, 50, 50], bottom: [0, 50, 50, 50],
    }[edge]);
    for (const item of panes(layout).flatMap(node => node.tabs)) {
      expect(panes(result).flatMap(node => node.tabs).find(candidate => candidate.id === item.id)).toBe(item);
    }
    expect(validLayout(JSON.parse(JSON.stringify(result)))).toBe(true);
  });

  it("collapses an emptied source before splitting a different pane and preserves editor targets", () => {
    const editor = { ...diff, tabs: [{ ...diff.tabs[0], widget: "terminal" as const, file: { path: "src/request.ts", line: 18 } }] };
    const saved = { id: "split", axis: "horizontal" as const, ratio: .3, first: editor, second: chat };
    const result = splitTab(saved, "patch", "chat", "bottom", "docked");
    expect(panes(result).map(node => node.id)).toEqual(["chat", "docked"]);
    expect(pane(result, "chat")).toBe(chat);
    expect(pane(result, "docked").tabs[0]).toBe(editor.tabs[0]);
    const region = layoutRegions(result).find(({ node }) => node.id === "docked")!;
    expect([region.x, region.y, region.width, region.height]).toEqual([0, 50, 100, 50]);
    expect(splitTab(diff, "patch", "diff", "left")).toBe(diff);
    expect(splitTab(layout, "missing", "chat", "left")).toBe(layout);
    expect(splitTab(layout, "shell", "missing", "right")).toBe(layout);
  });

  it("promotes the sibling when explicitly closing a pane, including removal of the final pane", () => {
    const result = closePane(layout, "diff");
    expect(result && "second" in result ? result.second : null).toBe(evidence);
    const final = closePane(result, "evidence");
    expect(final).toBe(chat);
    expect(closePane(final, "chat")).toBeNull();
    expect(closePane(null, "chat")).toBeNull();
  });

  it("renders inactive widget hosts too, with accessible tabs and nested keyboard splitters", () => {
    const first = markup(layout);
    expect(first).toContain('aria-label="Terminal pane"');
    expect(first).toContain('role="separator" tabindex="0"');
    expect(first).toContain('aria-orientation="horizontal"');
    expect(first).toContain('aria-orientation="vertical"');
    expect(first).toContain('role="tablist" aria-label="Pane widgets"');
    expect(first).toContain('aria-haspopup="menu" aria-expanded="false" aria-keyshortcuts="Shift+F10"');
    expect(first).not.toContain('aria-label="Close active widget"');
    expect(first).not.toContain('role="menu"');
    expect(first).toContain('id="widget-draft" role="tabpanel" aria-labelledby="tab-draft" hidden=""');
    expect(first).toContain('id="widget-shell" role="tabpanel" aria-labelledby="tab-shell" style=');
    expect(first).toContain('data-session="draft"');
    expect(first).not.toContain('aria-label="Move pane"');
    expect(first).toContain('<header class="pane-toolbar" draggable="true">');
    expect(first).toContain('aria-label="New tab" aria-keyshortcuts="Meta+t Control+t"');
    expect(first).not.toContain('aria-label="Split side by side"');
    expect(first).not.toContain('aria-label="Split stacked"');
    expect(first).not.toContain('<select');
    const second = markup({ id: "only", widget: "brief" }, "second");
    expect(second).toContain('aria-label="Change brief pane"');
    expect(second).not.toContain('aria-label="Terminal pane"');
    expect(second).toContain('aria-label="Close pane"');
    expect(second).not.toContain('aria-label="Close pane" disabled=""');
  });

  it("renders the same complete host set and deterministic order across splits, tab and pane moves", () => {
    const sessions = (root: Layout) => [...markup(root).matchAll(/data-session="([^"]+)"/g)].map(match => match[1]);
    const before = sessions(layout);
    expect(sessions(moveTab(layout, "draft", "diff"))).toEqual(before);
    expect(sessions(moveTab(layout, "brief", "chat", "draft"))).toEqual(before);
    expect(sessions(movePane(layout, "chat", "evidence"))).toEqual(before);
    expect(sessions(splitTab(layout, "shell", "diff", "left"))).toEqual(before);
    expect(sessions(moveTab(layout, "patch", "chat"))).toEqual(before);
    expect(sessions(moveTab(moveTab(layout, "patch", "chat"), "proof", "chat"))).toEqual(before);
    const split = replacePane(layout, "diff", node => ({ id: "split", axis: "horizontal", ratio: .5, first: node, second: { id: "new", tabs: [], activeTab: null } }));
    expect(sessions(split)).toEqual(before);
    expect(sessions(closeWidget(layout, "chat", "shell"))).toEqual(before.filter(id => id !== "shell"));
  });
});

describe("Neovim terminals in the originating pane", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("opens a Neovim terminal without replacing the chat, drafts, or sibling sessions", () => {
    const reference = { path: "src/request.ts", line: 12, endLine: 16 };
    const result = openEditorTab(layout, "draft", reference);
    const target = pane(result, "chat");
    const opened = target.tabs.at(-1)!;
    expect(opened).toEqual({ id: expect.any(String), widget: "terminal", file: reference });
    expect(opened.file).not.toBe(reference);
    expect(target.activeTab).toBe(opened.id);
    expect(target.tabs.slice(0, -1)).toEqual(chat.tabs);
    target.tabs.slice(0, -1).forEach((item, index) => expect(item).toBe(chat.tabs[index]));
    expect(pane(result, "diff")).toBe(diff);
    expect(pane(result, "evidence")).toBe(evidence);
    expect(chat.tabs).toHaveLength(3);
  });

  it("never replaces an existing terminal when another reference targets the same file", () => {
    let result = openEditorTab(layout, "draft", { path: "src/request.ts", line: 12 });
    const first = pane(result, "chat").tabs.at(-1)!;
    result = openEditorTab(result, "draft", { path: "src/request.ts", line: 28 });
    const second = pane(result, "chat").tabs.at(-1)!;
    expect(ids(result, "chat")).toEqual(["draft", "shell", "brief", first.id, second.id]);
    expect(first.id).not.toBe(second.id);
    expect(pane(result, "chat").tabs.at(-2)).toBe(first);
    expect(first.file).toEqual({ path: "src/request.ts", line: 12 });
    expect(second.file).toEqual({ path: "src/request.ts", line: 28 });
    expect(pane(result, "chat").activeTab).toBe(second.id);
  });

  it("follows the source's current pane after it moves without replacing prior editors", () => {
    let result = openEditorTab(layout, "draft", { path: "src/request.ts", line: 1 });
    const originalFileId = pane(result, "chat").activeTab!;
    result = moveTab(result, "draft", "diff");
    result = openEditorTab(result, "draft", { path: "src/request.ts", line: 8 });
    const movedFileId = pane(result, "diff").activeTab!;
    expect(movedFileId).not.toBe(originalFileId);
    expect(ids(result, "chat")).toEqual(["shell", "brief", originalFileId]);
    expect(pane(result, "chat").tabs.at(-1)?.file?.line).toBe(1);
    expect(ids(result, "diff")).toEqual(["patch", "draft", movedFileId]);
    result = moveTab(result, movedFileId, "evidence");
    expect(pane(result, "evidence").tabs.at(-1)?.file).toEqual({ path: "src/request.ts", line: 8 });
  });

  it("opens from an explorer and preserves normal tab close and pane collapse behavior", () => {
    const explorer: Pane = { id: "files", tabs: [{ id: "tree", widget: "explorer" }], activeTab: "tree" };
    const opened = openEditorTab(explorer, "tree", { path: "README.md" });
    const fileId = pane(opened, "files").activeTab!;
    expect(closeWidget(opened, "files", fileId)).toEqual(explorer);
    const onlyFile = closeWidget(opened, "files", "tree");
    expect(ids(onlyFile, "files")).toEqual([fileId]);
    expect(closeWidget(onlyFile, "files", fileId)).toBeNull();
  });

  it("ignores missing source hosts and malformed references", () => {
    expect(openEditorTab(null, "draft", { path: "README.md" })).toBeNull();
    expect(openEditorTab(layout, "closed-host", { path: "README.md" })).toBe(layout);
    expect(openEditorTab(layout, "draft", { path: "" })).toBe(layout);
    expect(openEditorTab(layout, "draft", { path: "README.md", line: 0 })).toBe(layout);
  });

  it("clears obsolete file metadata on widget replacement while retaining the session ID", () => {
    const opened = openEditorTab(layout, "draft", { path: "src/request.ts", line: 3 });
    const id = pane(opened, "chat").activeTab!;
    const changed = changeWidget(opened, id, "explorer");
    expect(pane(changed, "chat").tabs.at(-1)).toEqual({ id, widget: "explorer" });
    expect(pane(changed, "chat").activeTab).toBe(id);
    expect(pane(changed, "chat").tabs[0]).toBe(chat.tabs[0]);
    expect(pane(changed, "diff")).toBe(diff);
    expect(validLayout(changed)).toBe(true);
  });

  it("round-trips explorer/file metadata through persistence and legacy migration", () => {
    const explorer = changeWidget(layout, "patch", "explorer");
    const opened = openEditorTab(explorer, "patch", { path: "src/request.ts", line: 2, endLine: 4 });
    const serialized = JSON.parse(JSON.stringify(opened));
    expect(validLayout(serialized)).toBe(true);
    expect(migrateLayout(serialized)).toEqual(opened);
    expect(markup(serialized)).toContain('aria-label="request.ts pane"');
    expect(migrateLayout({ id: "old-tree", widget: "explorer" })).toEqual({ id: "old-tree", tabs: [{ id: "old-tree", widget: "explorer" }], activeTab: "old-tree" });
    const file = { path: "README.md", line: 2 };
    expect(migrateLayout({ id: "old-file", widget: "file", file })).toEqual({ id: "old-file", tabs: [{ id: "old-file", widget: "terminal", file }], activeTab: "old-file" });
    expect(validLayout({ id: "saved", tabs: [{ id: "old-file", widget: "file", file }], activeTab: "old-file" })).toBe(false);
    expect(migrateLayout({ id: "saved", tabs: [{ id: "old-file", widget: "file", file }], activeTab: "old-file" })).toEqual({ id: "saved", tabs: [{ id: "old-file", widget: "terminal", file }], activeTab: "old-file" });
  });

  it("rejects corrupt persisted file metadata rather than silently losing its target", () => {
    const invalid = [undefined, null, {}, { path: "" }, { path: "  " }, { path: 42 }, { path: "bad\u0000path" }, { path: "file.ts", line: 0 }, { path: "file.ts", line: -1 }, { path: "file.ts", line: 1.5 }, { path: "file.ts", line: "2" }, { path: "file.ts", line: Number.MAX_SAFE_INTEGER + 1 }, { path: "file.ts", endLine: 4 }, { path: "file.ts", line: 4, endLine: 2 }, { path: "file.ts", line: 2, endLine: 2.5 }];
    for (const file of invalid) {
      const saved = { id: "pane", tabs: [{ id: "file-tab", widget: "file", file }], activeTab: "file-tab" };
      expect(validLayout(saved), JSON.stringify(file)).toBe(false);
      expect(migrateLayout(saved)).toBeNull();
    }
  });

  it("titles file tabs by basename, exposes their full path, and only offers the explorer for manual addition", () => {
    const opened = openEditorTab(layout, "draft", { path: "src/nested/request.ts", line: 12 });
    const html = markup(opened);
    expect(html).toContain('title="src/nested/request.ts"');
    expect(html).toContain('<span>request.ts</span></button>');
    expect(html).not.toContain('Neovim ·');
    expect(markup(openEmptyTab(opened, "chat"))).toContain('<span>File explorer</span><kbd>F</kbd>');
    expect(html).not.toContain('value="file"');
    expect(markup(null)).toContain('value="explorer">File explorer</option>');
    expect(markup(null)).not.toContain('value="file"');
  });

  it("passes each stable host its file reference and own openFile callback, including inactive hosts", () => {
    const opened = openEditorTab(layout, "draft", { path: "src/request.ts", line: 12 });
    const fileId = pane(opened, "chat").activeTab!;
    vi.stubGlobal("localStorage", { getItem: () => JSON.stringify(opened) });
    const render = vi.fn(() => null);
    renderToStaticMarkup(<PaneLayout taskId="files" render={render} />);
    expect(render).toHaveBeenCalledWith("terminal", expect.any(Function), fileId, { path: "src/request.ts", line: 12 }, expect.any(Function));
    expect(render).toHaveBeenCalledWith("conversation", expect.any(Function), "draft", undefined, expect.any(Function));
    const calls = render.mock.calls as unknown as [unknown, unknown, string, unknown, unknown][];
    expect(new Set(calls.map(call => call[4])).size).toBe(calls.length);
    const sessions = (root: Layout) => [...markup(root).matchAll(/data-session="([^"]+)"/g)].map(match => match[1]);
    const before = sessions(opened);
    expect(sessions(moveTab(opened, fileId, "diff"))).toEqual(before);
    expect(sessions(movePane(opened, "chat", "evidence"))).toEqual(before);
    expect(sessions(moveTab(opened, "draft", "diff"))).toEqual(before);
  });
});

describe("empty tabs and widget selection", () => {
  afterEach(() => vi.unstubAllGlobals());
  const choices: [string, Widget, string][] = [["c", "conversation", "Chat"], ["b", "brief", "Change brief"], ["e", "evidence", "Evidence"], ["d", "diff", "Full diff"], ["t", "terminal", "Terminal"], ["f", "explorer", "File explorer"]];
  const keyEvent = { key: "c", altKey: false, shiftKey: false, metaKey: false, ctrlKey: false, repeat: false, isComposing: false, defaultPrevented: false };
  const chooserTarget = { closest: (selector: string) => selector === "[data-empty-tab]" ? {} : null } as Element;

  it("opens and selects an empty tab only in the focused nested pane without replacing sessions", () => {
    const result = openEmptyTab(layout, "diff");
    const selected = pane(result, "diff");
    expect(selected.tabs.at(-1)).toEqual({ id: expect.any(String), widget: "empty" });
    expect(selected.activeTab).toBe(selected.tabs.at(-1)!.id);
    expect(selected.tabs[0]).toBe(diff.tabs[0]);
    expect(pane(result, "chat")).toBe(chat);
    expect(pane(result, "evidence")).toBe(evidence);
    expect(layoutRegions(result).map(({ node, ...bounds }) => [node.id, bounds])).toEqual(layoutRegions(layout).map(({ node, ...bounds }) => [node.id, bounds]));
    expect(diff.tabs).toHaveLength(1);
  });

  it("reopens a fully closed workspace, keeps multiple empty tabs, and falls back from a removed focused pane", () => {
    const first = openEmptyTab(null) as Pane;
    expect(first.tabs).toEqual([{ id: first.activeTab, widget: "empty" }]);
    expect(validLayout(first)).toBe(true);
    const second = openEmptyTab(first, first.id) as Pane;
    expect(second.id).toBe(first.id);
    expect(second.tabs).toHaveLength(2);
    expect(second.tabs[0]).toBe(first.tabs[0]);
    expect(second.activeTab).not.toBe(first.activeTab);
    expect(closeWidget(second, second.id, second.activeTab!)).toEqual(first);
    expect(closeWidget(first, first.id, first.activeTab!)).toBeNull();
    expect(pane(openEmptyTab(layout, "removed-pane"), "chat").tabs.at(-1)!.widget).toBe("empty");
  });

  it("round-trips the selected empty tab, inactive empties, widget hosts and editor file metadata through storage", () => {
    const editor = openEditorTab(layout, "draft", { path: "src/main.tsx", line: 8 });
    const opened = openEmptyTab(openEmptyTab(editor, "chat"), "diff");
    const saved = JSON.parse(JSON.stringify(opened));
    expect(validLayout(saved)).toBe(true);
    const restored = migrateLayout(saved);
    expect(restored).toEqual(opened);
    expect(pane(restored, "chat").tabs.at(-1)!.widget).toBe("empty");
    expect(pane(restored, "diff").activeTab).toBe(pane(opened, "diff").activeTab);
    const html = markup(saved);
    expect(html).toContain('aria-label="New tab pane"');
    expect(html).toContain('data-session="draft"');
    expect(html).toContain('data-session="shell"');
    expect(html).not.toContain('>empty</p>');
    expect(html).toContain('title="src/main.tsx"');
    const inactive = replacePane(restored, "diff", node => "tabs" in node ? { ...node, activeTab: "patch" } : node);
    expect(migrateLayout(JSON.parse(JSON.stringify(inactive)))).toEqual(inactive);
    expect(markup(inactive)).toContain(`id="widget-${pane(restored, "diff").activeTab}" role="tabpanel" aria-labelledby="tab-${pane(restored, "diff").activeTab}" hidden=""`);
  });

  it.each(choices)("converts key %s to %s in place, preserving every other host and persisted selection", (key, widget, name) => {
    const opened = openEmptyTab(layout, "diff");
    const id = pane(opened, "diff").activeTab!;
    const choice = emptyTabWidget({ ...keyEvent, key }, chooserTarget);
    expect(choice).toBe(widget);
    const result = changeWidget(opened, id, choice!);
    expect(pane(result, "diff").tabs.at(-1)).toEqual({ id, widget });
    expect(pane(result, "diff").activeTab).toBe(id);
    expect(pane(result, "diff").tabs[0]).toBe(diff.tabs[0]);
    expect(pane(result, "chat")).toBe(chat);
    expect(pane(result, "evidence")).toBe(evidence);
    expect(migrateLayout(JSON.parse(JSON.stringify(result)))).toEqual(result);
    const html = markup(opened);
    expect(html).toContain(`aria-keyshortcuts="${key}"`);
    expect(html).toContain(`<span>${name}</span><kbd>${key.toUpperCase()}</kbd>`);
    expect(markup(result)).toContain(`data-session="${id}">${widget}</p>`);
  });

  it.each(["altKey", "shiftKey", "metaKey", "ctrlKey", "repeat", "isComposing", "defaultPrevented"] as const)("ignores chooser keys with %s", flag => {
    expect(emptyTabWidget({ ...keyEvent, [flag]: true }, chooserTarget)).toBeUndefined();
  });

  it("ignores unrelated keys, focus outside an empty tab, and typing/popup/hidden ancestors", () => {
    expect(emptyTabWidget({ ...keyEvent, key: "x" }, chooserTarget)).toBeUndefined();
    expect(emptyTabWidget(keyEvent, null)).toBeUndefined();
    expect(emptyTabWidget(keyEvent, { closest: () => null } as unknown as Element)).toBeUndefined();
    const blocked = { closest: () => ({}) } as unknown as Element;
    expect(emptyTabWidget(keyEvent, blocked)).toBeUndefined();
  });

  it("moves and drag-splits empty tabs normally without altering chat/editor identities", () => {
    const opened = openEmptyTab(layout, "chat");
    const id = pane(opened, "chat").activeTab!;
    const empty = pane(opened, "chat").tabs.at(-1)!;
    const moved = moveTab(opened, id, "diff");
    expect(pane(moved, "diff").tabs.at(-1)).toBe(empty);
    const split = splitTab(moved, id, "evidence", "right", "chooser-pane");
    expect(pane(split, "chooser-pane").tabs).toEqual([empty]);
    expect(pane(split, "chooser-pane").activeTab).toBe(id);
    expect(pane(split, "chat").tabs[0]).toBe(chat.tabs[0]);
    expect(pane(split, "chat").tabs[1]).toBe(chat.tabs[1]);
    expect(validLayout(JSON.parse(JSON.stringify(split)))).toBe(true);
    expect(closeWidget(split, "chooser-pane", id)).toEqual(closeWidget(opened, "chat", id));
  });

  it.each([
    ["src/app.tsx", "file-code2"], ["photo.PNG", "file-image"], ["package.json", "file-json2"],
    ["config.toml", "braces"], ["README.md", "file-text"], ["archive.bin", "file"],
    ["C:\\src\\app.py", "file-code2"],
  ])("gives editor file %s its category icon and basename-only title", (path, icon) => {
    const opened = openEditorTab(diff, "patch", { path });
    const id = pane(opened, "diff").activeTab!;
    const html = markup(opened);
    const button = html.match(new RegExp(`<button id="tab-${id}"[^]*?</button>`))![0];
    expect(button).toContain(`class="lucide lucide-${icon}"`);
    expect(button).toContain(`<span>${path.split(/[\\/]/).at(-1)}</span>`);
    expect(button).not.toContain("Neovim");
  });

  it("uses distinct widget icons on tabs without exposing decorative SVGs to assistive technology", () => {
    let all: Layout = layout;
    all = changeWidget(all, "patch", "explorer");
    const html = markup(all);
    for (const icon of ["message-square", "terminal", "file-text", "folder-tree", "shield-check"]) {
      expect(html).toContain(`class="lucide lucide-${icon}" aria-hidden="true"`);
    }
    expect(markup(layout)).toContain('class="lucide lucide-git-compare-arrows" aria-hidden="true"');
  });
});
