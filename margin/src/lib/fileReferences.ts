export type FileReference = { path: string; line?: number; endLine?: number };

function positiveInteger(value: string): number | null {
  if (!/^\d+$/.test(value)) return null;
  const number = Number(value);
  return Number.isSafeInteger(number) && number > 0 ? number : null;
}

/**
 * Parse a local chat link without touching the filesystem. Returns a normalized
 * worktree-relative path; the native file reader must still validate containment
 * (including symlinks). A line is one-based; an optional column is validated but
 * not returned.
 */
export function parseFileReference(href: string, worktreePath: string): FileReference | null {
  if (!href || /[\u0000-\u001f\u007f]/.test(href) || href.includes("?")) return null;
  let path = href;
  let line: number | undefined;
  let endLine: number | undefined;

  const hash = path.indexOf("#");
  if (hash !== -1) {
    const range = /^L(\d+)(?:-L(\d+))?$/.exec(path.slice(hash + 1));
    if (!range) return null;
    const start = positiveInteger(range[1]);
    const end = range[2] === undefined ? undefined : positiveInteger(range[2]);
    if (start === null || end === null || (end !== undefined && end < start)) return null;
    line = start;
    endLine = end;
    path = path.slice(0, hash);
  } else {
    const suffix = /:(\d+)(?::(\d+))?$/.exec(path);
    if (suffix) {
      const start = positiveInteger(suffix[1]);
      const column = suffix[2] === undefined ? undefined : positiveInteger(suffix[2]);
      if (start === null || column === null) return null;
      line = start;
      path = path.slice(0, suffix.index);
    }
  }

  // Do not use URL.pathname: URL normalization removes traversal segments before
  // we can reject them. Only local file authorities are supported.
  if (/^file:/i.test(path)) {
    const file = /^file:\/\/(localhost)?(\/.*)$/i.exec(path);
    if (!file) return null;
    path = file[2];
  }
  try {
    path = decodeURIComponent(path);
  } catch {
    return null;
  }
  if (!path || /[\u0000-\u001f\u007f]/.test(path)) return null;
  path = path.replace(/\\/g, "/");
  // The leading slash in file:///C:/... is URL syntax, not a Unix root.
  if (/^\/[a-z]:\//i.test(path)) path = path.slice(1);
  const root = worktreePath.replace(/\\/g, "/");
  const windows = /^[a-z]:\//i.test(root);
  const absoluteWindows = /^[a-z]:\//i.test(path);
  // Reject schemes, malformed line suffixes, drive-relative paths, and UNC URLs.
  if (path.includes(":") && !absoluteWindows) return null;
  if (absoluteWindows && path.slice(2).includes(":")) return null;
  if (path.startsWith("//") || root.startsWith("//")) return null;
  if (!(windows || root.startsWith("/"))) return null;

  const parts = path.split("/");
  const rootParts = root.split("/").filter((part) => part !== "" && part !== ".");
  if (
    parts.some((part) => part === ".." || part.toLowerCase() === ".git") ||
    rootParts.includes("..")
  )
    return null;
  const normalized = parts.filter((part) => part !== "" && part !== ".");
  const absolute = absoluteWindows || path.startsWith("/");
  let relative: string[];
  if (absolute) {
    if (absoluteWindows !== windows) return null;
    if (normalized.length <= rootParts.length) return null;
    if (
      !rootParts.every((part, index) =>
        windows
          ? part.toLowerCase() === normalized[index]?.toLowerCase()
          : part === normalized[index],
      )
    )
      return null;
    relative = normalized.slice(rootParts.length);
  } else {
    // A bare title or fragment is not a file reference. Directory separators or
    // a filename extension provide an explicit local-path signal.
    if (!path.includes("/") && !/\.[^./]+$/.test(path)) return null;
    relative = normalized;
  }
  if (!relative.length || path.endsWith("/")) return null;
  return {
    path: relative.join("/"),
    ...(line === undefined ? {} : { line }),
    ...(endLine === undefined ? {} : { endLine }),
  };
}
