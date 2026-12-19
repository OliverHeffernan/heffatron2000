import { useContext, useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import { showContextMenu, type MenuEntry } from "../../lib/contextMenu";
import { useRendered } from "../../lib/luaUi";
import { SelectThread } from "../../lib/allTasks";
import { CardRows, MenuBefore } from "../app/Segments";
import { working } from "../../lib/format";
import { request as requestThreadInfo } from "../../lib/threadInfo";
import type { Task } from "../../lib/types";
import { folderName, sidebarSections, threadsOf, workspaceSummary, type Workspace } from "../../lib/workspaces";
import { WorkspaceInfo } from "./WorkspaceInfo";
import "./WorkspaceList.css";

/** How long the pointer rests on a row before its folder's info shows. */
const showDelay = 500;
/** How long the info stays after the pointer leaves, so it can move onto the card. */
const hideDelay = 150;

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

/** The sidebar's workspaces, every device's together: idle ones as a queue, and working
 *  ones in their own section at the foot of the sidebar (see `sidebarSections`).
 *  Double-click a name, or right-click it, to rename it. */
export function WorkspaceList(props: WorkspaceListProps) {
  const { workspaces, tasks, selected, select, rename, close, entering } = props;
  const [renaming, setRenaming] = useState<string | null>(null);
  const [closing, setClosing] = useState<string | null>(null);

  // The hovered or keyboard focused row whose folder's info shows beside the sidebar.
  const [info, setInfo] = useState<{ id: string; row: HTMLElement } | null>(null);
  const timer = useRef(0);
  const later = (next: typeof info, delay: number) => {
    window.clearTimeout(timer.current);
    if (delay) timer.current = window.setTimeout(() => setInfo(next), delay);
    else setInfo(next);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    if (!info) return;
    const hide = () => later(null, 0);
    window.addEventListener("blur", hide);
    return () => window.removeEventListener("blur", hide);
  }, [info]);
  const shown =
    info && renaming !== info.id ? workspaces.find((item) => item.id === info.id) : undefined;

  const sections = sidebarSections(workspaces, tasks);
  const drawn = useRendered()?.workspaceRows;
  const selectThread = useContext(SelectThread);
  const row = (workspace: Workspace) => {
    const { status, label, detail } = workspaceSummary(workspace, tasks);
    const lines = drawn?.[workspace.id];
    const builtIn: MenuEntry[] = [
      { text: "Rename…", action: () => setRenaming(workspace.id) },
      "separator",
      { text: "Close Workspace", action: () => close(workspace.id) },
    ];
    return (
      <span
        key={workspace.id}
        className={`task-row has-archive-action${entering.has(workspace.id) ? " task-row-entering" : ""}`}
        onPointerEnter={(event) => {
          if (event.pointerType !== "mouse") return;
          // Asked for now, so it has usually arrived by the time the card shows.
          requestThreadInfo(workspace.folder, workspace.device);
          // Moving between rows while one shows switches at once, as tooltips do.
          later({ id: workspace.id, row: event.currentTarget }, info ? 0 : showDelay);
        }}
        onPointerLeave={() => later(null, hideDelay)}
        onPointerDown={() => later(null, 0)}
      >
        {renaming === workspace.id ? (
          <RenameField
            name={workspace.name}
            done={() => setRenaming(null)}
            rename={(name) => rename(workspace.id, name)}
          />
        ) : lines ? (
          // init.lua's heffatron.ui.workspace_row draws it. Its items may be buttons, so the
          // entry is a div acting as one; a Lua menu inside lists under Rename and Close.
          <MenuBefore.Provider value={builtIn}>
            <div
              role="button"
              tabIndex={0}
              className="task-card task-card-lua"
            aria-current={selected === workspace.id ? "page" : undefined}
              aria-describedby={
                shown?.id === workspace.id ? `workspace-info-${workspace.id}` : undefined
              }
              onClick={() => select(workspace.id)}
              onDoubleClick={() => setRenaming(workspace.id)}
              onFocus={(event) => {
                // Only keyboard focus; a click hides it.
                if (event.currentTarget.matches(":focus-visible"))
                  later({ id: workspace.id, row: event.currentTarget.parentElement! }, 0);
              }}
              onBlur={() => later(null, 0)}
              onKeyDown={(event) => {
                if (event.key === "Escape") later(null, 0);
                // A div standing in for a button opens on Enter and Space like one.
                if (lines && event.target === event.currentTarget && (event.key === "Enter" || event.key === " ")) {
                  event.preventDefault();
                  select(workspace.id);
                }
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                later(null, 0);
                void showContextMenu(builtIn, event.clientX, event.clientY);
              }}
            >
              <CardRows rows={lines} select={selectThread} />
            </div>
          </MenuBefore.Provider>
        ) : (
          <button
            className="task-card"
            aria-current={selected === workspace.id ? "page" : undefined}
            aria-describedby={
              shown?.id === workspace.id ? `workspace-info-${workspace.id}` : undefined
            }
            onClick={() => select(workspace.id)}
            onDoubleClick={() => setRenaming(workspace.id)}
            onFocus={(event) => {
              // Only keyboard focus; a click hides it.
              if (event.currentTarget.matches(":focus-visible"))
                later({ id: workspace.id, row: event.currentTarget.parentElement! }, 0);
            }}
            onBlur={() => later(null, 0)}
            onKeyDown={(event) => {
              if (event.key === "Escape") later(null, 0);
              // A div standing in for a button opens on Enter and Space like one.
              if (lines && event.target === event.currentTarget && (event.key === "Enter" || event.key === " ")) {
                event.preventDefault();
                select(workspace.id);
              }
            }}
            onContextMenu={(event) => {
              event.preventDefault();
              later(null, 0);
              void showContextMenu(builtIn, event.clientX, event.clientY);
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
  };

  return (
    <>
      {shown && info && (
        <WorkspaceInfo
          id={`workspace-info-${shown.id}`}
          workspaceId={shown.id}
          folder={shown.folder}
          device={shown.device}
          busy={threadsOf(shown, tasks).some(working)}
          row={info.row}
          enter={() => window.clearTimeout(timer.current)}
          leave={() => later(null, hideDelay)}
        />
      )}
      {(["idle", "working"] as const).map((section) =>
        sections[section].length || section === "idle" ? (
          <div
            key={section}
            className={section === "idle" ? "task-list-top" : "task-list-working"}
            role="group"
            aria-label={section === "idle" ? "Workspaces" : "Working workspaces"}
            onScroll={() => later(null, 0)}
          >
            {sections[section].map(row)}
          </div>
        ) : null,
      )}
    </>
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
