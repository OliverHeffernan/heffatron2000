import { useState, type KeyboardEvent } from "react";
import { RefreshCw } from "lucide-react";
import { api } from "../../lib/api";
import type { FileReference } from "../../lib/fileReferences";
import type { MarginApi } from "../../lib/types";
import { ExplorerDirectory } from "./ExplorerDirectory";
import "./FileExplorerPane.css";

function moveInTree(event: KeyboardEvent<HTMLElement>) {
  if (!["ArrowDown", "ArrowUp", "Home", "End", "ArrowLeft", "ArrowRight"].includes(event.key))
    return;
  const buttons = [
    ...event.currentTarget.querySelectorAll<HTMLButtonElement>("button[data-explorer-entry]"),
  ];
  const target = event.target as HTMLButtonElement;
  const index = buttons.indexOf(target);
  if (index < 0) return;
  let next: HTMLButtonElement | undefined;
  if (event.key === "Home") next = buttons[0];
  if (event.key === "End") next = buttons.at(-1);
  if (event.key === "ArrowDown") next = buttons[Math.min(buttons.length - 1, index + 1)];
  if (event.key === "ArrowUp") next = buttons[Math.max(0, index - 1)];
  if (event.key === "ArrowLeft")
    next = buttons.find((button) => button.dataset.explorerEntry === target.dataset.parentPath);
  if (
    event.key === "ArrowRight" &&
    target.getAttribute("aria-expanded") === "true" &&
    buttons[index + 1]?.dataset.parentPath === target.dataset.explorerEntry
  )
    next = buttons[index + 1];
  if (next) {
    event.preventDefault();
    next.focus();
  }
}

interface FileExplorerPaneProps {
  task: { id: string };
  openFile: (reference: FileReference) => void;
  client?: Pick<MarginApi, "listFiles">;
}

/** The thread's worktree as a folder tree. Opening a file opens it in Neovim. */
export function FileExplorerPane({ task, openFile, client = api }: FileExplorerPaneProps) {
  const [refresh, setRefresh] = useState(0);
  return (
    <div className="file-explorer-pane">
      <div className="explorer-toolbar">
        <span className="explorer-current-path">Worktree files</span>
        <button
          aria-label="Refresh files"
          title="Refresh files"
          onClick={() => setRefresh((value) => value + 1)}
        >
          <RefreshCw size={13} />
        </button>
      </div>
      <nav className="explorer-tree" aria-label="Worktree files" onKeyDown={moveInTree}>
        <ExplorerDirectory
          key={task.id}
          taskId={task.id}
          path=""
          client={client}
          refresh={refresh}
          openFile={openFile}
        />
      </nav>
    </div>
  );
}
