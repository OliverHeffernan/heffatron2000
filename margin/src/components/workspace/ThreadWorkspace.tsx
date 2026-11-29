import { lazy, Suspense, useEffect, useState } from "react";
import type { FileReference } from "../../lib/fileReferences";
import type { Widget } from "../../lib/layout";
import type { ShortcutMap } from "../../lib/shortcuts";
import type { Task } from "../../lib/types";
import { PaneLayout } from "../panes/PaneLayout";
import { FullDiffPane } from "../widgets/FullDiffPane";
import { WidgetAttention } from "./WidgetAttention";
import { Workspace } from "./Workspace";

const TerminalPane = lazy(() => import("../widgets/TerminalPane"));
const FileExplorerPane = lazy(() =>
  import("../widgets/FileExplorerPane").then((module) => ({ default: module.FileExplorerPane })),
);

type OpenedFile = FileReference | undefined;
type OpenFile = (reference: FileReference) => void;

/** The widgets that show the thread's chat and saved review. */
const reviewWidgets: Widget[] = ["conversation", "brief", "evidence"];

interface ThreadWorkspaceProps {
  task: Task;
  active: boolean;
  update: (task: Task) => void;
  mode: string;
  setMode: (mode: string) => void;
  shortcuts?: ShortcutMap;
  openRequest?: { file: FileReference; nonce: number };
}

/** One thread's pane layout. It mounts on first view and stays mounted, so terminals keep running. */
export function ThreadWorkspace(props: ThreadWorkspaceProps) {
  const { task, active, update, mode, setMode, shortcuts, openRequest } = props;
  const [visited, setVisited] = useState(active);
  useEffect(() => {
    if (active) setVisited(true);
  }, [active]);

  function widget(
    kind: Widget,
    change: (widget: Widget) => void,
    file: OpenedFile,
    open: OpenFile,
  ) {
    if (reviewWidgets.includes(kind)) {
      return (
        <div className="review-widget">
          <Workspace
            task={task}
            update={update}
            tab={kind}
            setTab={change}
            openReference={open}
            shortcuts={shortcuts}
          />
        </div>
      );
    }
    return (
      <>
        <WidgetAttention task={task} openChat={() => change("conversation")} />
        {kind === "terminal" && (
          <Suspense fallback={<p className="caption">Loading terminal…</p>}>
            <TerminalPane taskId={task.id} file={file} />
          </Suspense>
        )}
        {kind === "diff" && <FullDiffPane task={task} />}
        {kind === "explorer" && (
          <Suspense fallback={<p className="caption">Loading files…</p>}>
            <FileExplorerPane task={task} openFile={open} />
          </Suspense>
        )}
      </>
    );
  }

  return (
    <div className="thread-workspace" hidden={!active}>
      {(visited || active) && (
        <PaneLayout
          taskId={task.id}
          active={active}
          mode={mode}
          setMode={setMode}
          shortcuts={shortcuts}
          openRequest={openRequest}
          render={(kind, change, _id, file, openFile) => widget(kind, change, file, openFile)}
        />
      )}
    </div>
  );
}
