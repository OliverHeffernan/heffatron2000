import { useEffect, useState, type KeyboardEvent } from "react";
import { ChevronDown, ChevronRight, File, Folder, RefreshCw } from "lucide-react";
import { api } from "../lib/api";
import type { FileReference } from "../lib/fileReferences";
import type { FileEntry, MarginApi } from "../lib/types";
import "./FileExplorerPane.css";

export function sortFileEntries(entries: FileEntry[]) {
  return [...entries].sort((a, b) => Number(b.directory) - Number(a.directory) || a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" }));
}

function Directory({ taskId, path, client, refresh, openFile, depth = 0 }: {
  taskId: string; path: string; client: Pick<MarginApi, "listFiles">; refresh: number;
  openFile: (reference: FileReference) => void; depth?: number;
}) {
  const [entries, setEntries] = useState<FileEntry[]>([]);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [pending, setPending] = useState(true);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let alive = true;
    setPending(true);
    setError("");
    void client.listFiles(taskId, path).then(result => {
      if (alive) setEntries(sortFileEntries(result));
    }).catch(reason => { if (alive) setError(reason instanceof Error ? reason.message : String(reason)); })
      .finally(() => { if (alive) setPending(false); });
    return () => { alive = false; };
  }, [taskId, path, client, refresh, retry]);
  const toggle = (entry: FileEntry) => setExpanded(previous => {
    const next = new Set(previous);
    if (next.has(entry.path)) next.delete(entry.path); else next.add(entry.path);
    return next;
  });
  if (pending) return <p className="explorer-notice" role="status">Loading {path || "files"}…</p>;
  if (error) return <div className="explorer-notice" role="alert">Could not list {path || "files"}: {error} <button onClick={() => setRetry(value => value + 1)}>Retry</button></div>;
  if (!entries.length) return <p className="explorer-notice">{path ? "Empty folder." : "No files in this worktree."}</p>;
  return <ul className="explorer-entries">{entries.map(entry => <li key={entry.path}>
    <button
      className="explorer-entry"
      style={{ paddingLeft: 8 + depth * 12 }}
      data-explorer-entry={entry.path}
      data-parent-path={path}
      title={entry.directory ? entry.path : `Open ${entry.path} in Neovim`}
      aria-expanded={entry.directory ? expanded.has(entry.path) : undefined}
      onClick={() => entry.directory ? toggle(entry) : openFile({ path: entry.path })}
      onKeyDown={event => {
        if (entry.directory && ((event.key === "ArrowRight" && !expanded.has(entry.path)) || (event.key === "ArrowLeft" && expanded.has(entry.path)))) {
          event.preventDefault(); event.stopPropagation(); toggle(entry);
        }
      }}
    >
      {entry.directory ? expanded.has(entry.path) ? <ChevronDown size={12} /> : <ChevronRight size={12} /> : <span className="explorer-chevron-space" />}
      {entry.directory ? <Folder size={13} /> : <File size={13} />}
      <span>{entry.name}</span>
    </button>
    {entry.directory && expanded.has(entry.path) && <Directory taskId={taskId} path={entry.path} client={client} refresh={refresh} openFile={openFile} depth={depth + 1} />}
  </li>)}</ul>;
}

function moveInTree(event: KeyboardEvent<HTMLElement>) {
  if (!["ArrowDown", "ArrowUp", "Home", "End", "ArrowLeft", "ArrowRight"].includes(event.key)) return;
  const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("button[data-explorer-entry]")];
  const target = event.target as HTMLButtonElement;
  const index = buttons.indexOf(target);
  if (index < 0) return;
  let next: HTMLButtonElement | undefined;
  if (event.key === "Home") next = buttons[0];
  if (event.key === "End") next = buttons.at(-1);
  if (event.key === "ArrowDown") next = buttons[Math.min(buttons.length - 1, index + 1)];
  if (event.key === "ArrowUp") next = buttons[Math.max(0, index - 1)];
  if (event.key === "ArrowLeft") next = buttons.find(button => button.dataset.explorerEntry === target.dataset.parentPath);
  if (event.key === "ArrowRight" && target.getAttribute("aria-expanded") === "true" && buttons[index + 1]?.dataset.parentPath === target.dataset.explorerEntry) next = buttons[index + 1];
  if (next) { event.preventDefault(); next.focus(); }
}

export function FileExplorerPane({ task, openFile, client = api }: {
  task: { id: string }; openFile: (reference: FileReference) => void; client?: Pick<MarginApi, "listFiles">;
}) {
  const [refresh, setRefresh] = useState(0);
  return <div className="file-explorer-pane">
    <div className="explorer-toolbar">
      <span className="explorer-current-path">Worktree files</span>
      <button aria-label="Refresh files" title="Refresh files" onClick={() => setRefresh(value => value + 1)}><RefreshCw size={13} /></button>
    </div>
    <nav className="explorer-tree" aria-label="Worktree files" onKeyDown={moveInTree}>
      <Directory key={task.id} taskId={task.id} path="" client={client} refresh={refresh} openFile={openFile} />
    </nav>
  </div>;
}
