import type { KeyboardEvent } from "react";
import { ChevronDown, ChevronRight, File, Folder } from "lucide-react";
import type { FileEntry } from "../../lib/types";

interface ExplorerEntryProps {
  entry: FileEntry;
  /** The folder this entry is listed in, for moving focus to it with ArrowLeft. */
  parentPath: string;
  depth: number;
  expanded: boolean;
  toggle: () => void;
  open: () => void;
}

/** A file or folder button in the explorer tree. Folders open with ArrowRight and close with ArrowLeft. */
export function ExplorerEntry(props: ExplorerEntryProps) {
  const { entry, parentPath, depth, expanded, toggle, open } = props;
  const onKeyDown = (event: KeyboardEvent) => {
    const opens = event.key === "ArrowRight" && !expanded;
    const closes = event.key === "ArrowLeft" && expanded;
    if (!entry.directory || !(opens || closes)) return;
    event.preventDefault();
    event.stopPropagation();
    toggle();
  };
  const Chevron = expanded ? ChevronDown : ChevronRight;
  return (
    <button
      className="explorer-entry"
      style={{ paddingLeft: 8 + depth * 12 }}
      data-explorer-entry={entry.path}
      data-parent-path={parentPath}
      title={entry.directory ? entry.path : `Open ${entry.path} in Neovim`}
      aria-expanded={entry.directory ? expanded : undefined}
      onClick={entry.directory ? toggle : open}
      onKeyDown={onKeyDown}
    >
      {entry.directory ? <Chevron size={12} /> : <span className="explorer-chevron-space" />}
      {entry.directory ? <Folder size={13} /> : <File size={13} />}
      <span>{entry.name}</span>
    </button>
  );
}
