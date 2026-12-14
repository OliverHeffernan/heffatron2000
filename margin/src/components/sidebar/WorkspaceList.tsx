import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import { showContextMenu } from "../../lib/contextMenu";
import { working } from "../../lib/format";
import { panesOf } from "../../lib/layout";
import type { Task } from "../../lib/types";
import { folderName, type Workspace } from "../../lib/workspaces";
import "./WorkspaceList.css";

interface WorkspaceListProps {
  workspaces: Workspace[];
  tasks: Task[];
  selected: string;
  select: (id: string) => void;
  rename: (id: string, name: string) => void;
  close: (id: string) => void;
  /** Workspaces just made, whose rows open into the list. */
  entering: ReadonlySet<string>;
}

/** The workspace's chats plus every sub-thread whose root ancestor is one of them, each
 *  once. Sub-threads run in their own worktree folders, so they go by ancestry instead. */
function threadsUnder(chats: Task[], tasks: Task[]) {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const roots = new Set(chats.map((task) => task.id));
  const found = new Map(chats.map((task) => [task.id, task]));
  for (const task of tasks) {
    if (!task.parentId || found.has(task.id)) continue;
    const seen = new Set<string>();
    let root: Task | undefined = task;
    while (root?.parentId && !seen.has(root.id)) {
      seen.add(root.id);
      root = byId.get(root.parentId);
    }
    if (root && roots.has(root.id)) found.set(task.id, task);
  }
  return [...found.values()];
}

/** A workspace's terminals and chats, and how many threads, sub-threads included, are
 *  working or need you. */
function summary(workspace: Workspace, tasks: Task[]) {
  const tabs = panesOf(workspace.layout).flatMap((pane) => pane.tabs);
  const chats = tabs
    .filter((item) => item.widget === "chat")
    .map((item) => tasks.find((task) => task.id === item.taskId))
    .filter((task): task is Task => Boolean(task));
  const terminals = tabs.filter((item) => item.widget === "terminal").length;
  const browsers = tabs.filter((item) => item.widget === "browser").length;
  const threads = threadsUnder(chats, tasks);
  const busy = threads.filter(working).length;
  const attention = threads.filter(
    (task) => task.status === "needsApproval" || task.status === "error" || task.approvals.length,
  ).length;
  const parts = [
    terminals && `${terminals} terminal${terminals === 1 ? "" : "s"}`,
    chats.length && `${chats.length} chat${chats.length === 1 ? "" : "s"}`,
    browsers && `${browsers} browser${browsers === 1 ? "" : "s"}`,
  ].filter(Boolean);
  const status = attention ? "needsApproval" : busy ? "running" : "idle";
  const label = attention
    ? `${attention} need${attention === 1 ? "s" : ""} you`
    : busy
      ? `${busy} working`
      : parts.join(" · ") || "Empty";
  return { status, label, detail: attention || busy ? parts.join(" · ") : "" };
}

/** The sidebar's workspaces. Double-click a name, or right-click it, to rename it. */
export function WorkspaceList(props: WorkspaceListProps) {
  const { workspaces, tasks, selected, select, rename, close, entering } = props;
  const [renaming, setRenaming] = useState<string | null>(null);
  const [closing, setClosing] = useState<string | null>(null);
  return (
    <div className="task-list-top" role="group" aria-label="Workspaces">
      {workspaces.map((workspace) => {
        const { status, label, detail } = summary(workspace, tasks);
        return (
          <span
            key={workspace.id}
            className={`task-row has-archive-action${entering.has(workspace.id) ? " task-row-entering" : ""}`}
          >
            {renaming === workspace.id ? (
              <RenameField
                name={workspace.name}
                done={() => setRenaming(null)}
                rename={(name) => rename(workspace.id, name)}
              />
            ) : (
              <button
                className="task-card"
                aria-current={selected === workspace.id ? "page" : undefined}
                title={workspace.folder}
                onClick={() => select(workspace.id)}
                onDoubleClick={() => setRenaming(workspace.id)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  void showContextMenu(
                    [
                      { text: "Rename…", action: () => setRenaming(workspace.id) },
                      "separator",
                      { text: "Close Workspace", action: () => close(workspace.id) },
                    ],
                    event.clientX,
                    event.clientY,
                  );
                }}
              >
                <span className="task-card-title">{workspace.name}</span>
                <span className="task-card-branch">{folderName(workspace.folder)}</span>
                <span className={`task-card-status ${status}`}>
                  <span className="status-dot" />
                  {label}
                  {detail && <span className="task-card-age">{detail}</span>}
                </span>
              </button>
            )}
            {renaming !== workspace.id && (
              <button
                type="button"
                className={`task-archive-action${closing === workspace.id ? " confirming" : ""}`}
                aria-label={
                  closing === workspace.id
                    ? `Confirm closing ${workspace.name}`
                    : `Close workspace: ${workspace.name}`
                }
                title={
                  closing === workspace.id
                    ? "Click again to close it. Its terminals stop; its chats stay in ht2 ls. A Git worktree it was in with no uncommitted changes is removed."
                    : "Close workspace"
                }
                onClick={() => {
                  if (closing === workspace.id) {
                    setClosing(null);
                    close(workspace.id);
                  } else setClosing(workspace.id);
                }}
                onBlur={() => setClosing((current) => (current === workspace.id ? null : current))}
              >
                <X size={14} aria-hidden="true" />
              </button>
            )}
          </span>
        );
      })}
    </div>
  );
}

/** A workspace's name, editable in place: Enter saves, Escape or leaving cancels. */
function RenameField(props: { name: string; done: () => void; rename: (name: string) => void }) {
  const { name, done, rename } = props;
  const [value, setValue] = useState(name);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  function save() {
    const next = value.trim();
    if (next && next !== name) rename(next);
    done();
  }
  return (
    <span className="task-card task-card-renaming">
      <input
        ref={input}
        className="task-rename"
        aria-label="Workspace name"
        value={value}
        maxLength={200}
        onChange={(event) => setValue(event.target.value)}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Enter") save();
          if (event.key === "Escape") done();
        }}
        onBlur={done}
      />
    </span>
  );
}
