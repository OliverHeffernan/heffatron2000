import { describe, expect, it } from "vitest";
import { parseFileReference } from "./fileReferences";

const root = "/work/project";

describe("local chat file references", () => {
  it.each([
    ["src/foo.ts", { path: "src/foo.ts" }],
    ["./src/foo.ts", { path: "src/foo.ts" }],
    ["README.md", { path: "README.md" }],
    ["src/foo.ts#L12", { path: "src/foo.ts", line: 12 }],
    ["src/foo.ts#L12-L19", { path: "src/foo.ts", line: 12, endLine: 19 }],
    ["src/foo.ts#L12-L12", { path: "src/foo.ts", line: 12, endLine: 12 }],
    ["src/foo.ts:12", { path: "src/foo.ts", line: 12 }],
    ["src/foo.ts:12:4", { path: "src/foo.ts", line: 12 }],
    ["src/my%20caf%C3%A9.ts#L2", { path: "src/my café.ts", line: 2 }],
    ["src/my café.ts", { path: "src/my café.ts" }],
    ["src/ leading and trailing .ts ", { path: "src/ leading and trailing .ts " }],
    ["/work/project/src/foo.ts:9", { path: "src/foo.ts", line: 9 }],
    ["file:///work/project/src/my%20file.ts#L3-L8", { path: "src/my file.ts", line: 3, endLine: 8 }],
    ["file://localhost/work/project/foo.ts", { path: "foo.ts" }],
  ])("parses %s", (href, expected) => {
    expect(parseFileReference(href, root)).toEqual(expected);
  });

  it.each([
    "", "title", "#L12", "#title", "foo.ts#title", "foo.ts?line=2", "src/",
    "foo.ts#L0", "foo.ts#L-1", "foo.ts#L1.5", "foo.ts#L4-L2",
    "foo.ts#L1-L0", "foo.ts#L1-2", "foo.ts#L1-L2#L3",
    "foo.ts:0", "foo.ts:-2", "foo.ts:1.5", "foo.ts:2:0", "foo.ts:2:-4",
    "foo.ts:2:1.5", "foo.ts:9007199254740992", "foo.ts#L9007199254740992",
    "foo.ts:2#L3", "../foo.ts", "src/../../foo.ts", "src/../foo.ts",
    "%2e%2e/foo.ts", "src%2f..%2ffoo.ts", "src\\..\\foo.ts",
    "src/%2e%2e%5cfoo.ts", "file:///work/project/../foo.ts",
    "file:///work/project/%2E%2E/foo.ts", "file://remote/work/project/foo.ts",
    ".git/config", "src/.git/index", "src/%2egit/config", "src/.GIT/config",
    "javascript:alert(1)", "javascript%3Aalert(1)", "https://example.com/foo.ts",
    "http://example.com/foo.ts", "mailto:foo@example.com", "data:text/plain,foo.ts",
    "file:src/foo.ts", "//remote/share/foo.ts", "foo%00.ts", "foo\n.ts", "bad%ZZ.ts",
    "/work/project-other/foo.ts", "/work/projectile/foo.ts", "/work/foo.ts",
    "/other/project/foo.ts", "/work/Project/foo.ts", "/work/project", "/work/project/",
    "C:/work/project/foo.ts", "C:foo.ts",
  ])("rejects %s", href => {
    expect(parseFileReference(href, root)).toBeNull();
  });

  it("compares complete path prefixes, not basenames or reversed containment", () => {
    expect(parseFileReference("/different/project/foo.ts", root)).toBeNull();
    expect(parseFileReference("/work/project/foo.ts", "/work/project/subdir")).toBeNull();
    expect(parseFileReference("/work/project/subdir/foo.ts", root)).toEqual({ path: "subdir/foo.ts" });
    expect(parseFileReference("/work/project/foo.ts", `${root}/`)).toEqual({ path: "foo.ts" });
  });

  it.each([
    ["C:\\Work\\Project\\src\\Foo.ts:12:4", { path: "src/Foo.ts", line: 12 }],
    ["c:/work/PROJECT/src/Foo.ts#L2-L3", { path: "src/Foo.ts", line: 2, endLine: 3 }],
    ["file:///C:/Work/Project/src/my%20caf%C3%A9.ts#L8", { path: "src/my café.ts", line: 8 }],
    ["src\\Foo.ts#L1", { path: "src/Foo.ts", line: 1 }],
  ])("supports Windows paths: %s", (href, expected) => {
    expect(parseFileReference(href, "C:\\Work\\Project")).toEqual(expected);
  });

  it.each([
    "D:/Work/Project/foo.ts", "C:/Work/Project-other/foo.ts", "/Work/Project/foo.ts",
    "C:/Work/Project/../foo.ts", "file:///C:/Work/Project/%2e%2e/foo.ts",
    "C:\\Work\\Project\\.git\\config", "C:/Work/Project/src/.git/index",
    "C:/Work/Project/src/Foo.ts:ads", "C:src/Foo.ts", "file://server/C:/Work/Project/foo.ts",
  ])("rejects unsafe Windows paths: %s", href => {
    expect(parseFileReference(href, "C:\\Work\\Project")).toBeNull();
  });
});
