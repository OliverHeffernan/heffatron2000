import { useEffect, useState } from "react";
import type { FileReference } from "../../lib/fileReferences";
import type { FileEntry, MarginApi } from "../../lib/types";
import { ExplorerEntry } from "./ExplorerEntry";

interface ExplorerDirectoryProps {
  taskId: string;
  path: string;
  client: Pick<MarginApi, "listFiles">;
  /** Changes when the user asks to reload the tree. */
  refresh: number;
  openFile: (reference: FileReference) => void;
  depth?: number;
}

/** Folders first, then files, in natural name order. */
function sortFileEntries(entries: FileEntry[]) {
  return [...entries].sort((a, b) => {
    const folders = Number(b.directory) - Number(a.directory);
    return (
      folders || a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" })
    );
  });
}

function useDirectoryEntries(props: ExplorerDirectoryProps) {
  const { taskId, path, client, refresh } = props;
  const [entries, setEntries] = useState<FileEntry[]>([]);
  const [pending, setPending] = useState(true);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let alive = true;
    setPending(true);
    setError("");
    void client
      .listFiles(taskId, path)
      .then((result) => {
        if (alive) setEntries(sortFileEntries(result));
      })
      .catch((reason) => {
        if (alive) setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        if (alive) setPending(false);
      });
    return () => {
      alive = false;
    };
  }, [taskId, path, client, refresh, retry]);
  return { entries, pending, error, retry: () => setRetry((value) => value + 1) };
}

/** The entries of one folder, listed on demand, with its open subfolders nested inside. */
export function ExplorerDirectory(props: ExplorerDirectoryProps) {
  const { path, openFile, depth = 0 } = props;
  const { entries, pending, error, retry } = useDirectoryEntries(props);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const toggle = (entry: FileEntry) =>
    setExpanded((previous) => {
      const next = new Set(previous);
      if (next.has(entry.path)) next.delete(entry.path);
      else next.add(entry.path);
      return next;
    });
  const name = path || "files";
  if (pending) {
    return (
      <p className="explorer-notice" role="status">
        Loading {name}…
      </p>
    );
  }
  if (error) {
    return (
      <div className="explorer-notice" role="alert">
        Could not list {name}: {error} <button onClick={retry}>Retry</button>
      </div>
    );
  }
  if (!entries.length) {
    const empty = path ? "Empty folder." : "No files in this worktree.";
    return <p className="explorer-notice">{empty}</p>;
  }
  return (
    <ul className="explorer-entries">
      {entries.map((entry) => {
        const open = expanded.has(entry.path);
        return (
          <li key={entry.path}>
            <ExplorerEntry
              entry={entry}
              parentPath={path}
              depth={depth}
              expanded={open}
              toggle={() => toggle(entry)}
              open={() => openFile({ path: entry.path })}
            />
            {entry.directory && open && (
              <ExplorerDirectory {...props} path={entry.path} depth={depth + 1} />
            )}
          </li>
        );
      })}
    </ul>
  );
}
