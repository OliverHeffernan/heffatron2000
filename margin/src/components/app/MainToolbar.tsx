import type { CSSProperties } from "react";
import { GitBranch, Plus } from "lucide-react";
import { desktop } from "../../lib/api";
import type { Task } from "../../lib/types";

/** The colours JetBrains IDEs give projects, picked by name so a project keeps its colour. */
const projectColors = [
  "#e55b5b",
  "#e8894a",
  "#d9a343",
  "#5fb865",
  "#3fa8a0",
  "#4d8ef0",
  "#8c6cf0",
  "#c561d6",
  "#e25f9a",
];

/** On macOS the toolbar is the title bar, under the window buttons (see tauri.conf.json). */
const titleBar = desktop && navigator.userAgent.includes("Mac");

function projectColor(name: string) {
  let hash = 0;
  for (const char of name) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return projectColors[hash % projectColors.length];
}

/** "intellij-community" becomes "IC" and "atlas" becomes "AT", as on JetBrains project icons. */
function initials(name: string) {
  const words = name.split(/[\s._-]+/).filter(Boolean);
  const letters = words.length > 1 ? words[0][0] + words[1][0] : name.slice(0, 2);
  return letters.toUpperCase();
}

interface MainToolbarProps {
  task?: Task;
  /** Opens the new thread popup in `project`: a path, "" for none, or null for the default. */
  newThread: (project: string | null) => void;
  disabled: boolean;
}

/** The toolbar across the top of the window, as in JetBrains IDEs: the selected thread's
 *  project and branch on the left, tinted with the project's colour, and New thread on the right.
 *  On macOS it is also the window's title bar, which drags and zooms the window. */
export function MainToolbar({ task, newThread, disabled }: MainToolbarProps) {
  const name = task?.repoPath.split(/[\\/]/).filter(Boolean).at(-1) ?? "";
  const color = name ? projectColor(name) : "var(--faint)";
  return (
    <header
      className={titleBar ? "main-toolbar title-bar" : "main-toolbar"}
      style={{ "--project-color": color } as CSSProperties}
      data-tauri-drag-region={titleBar || undefined}
    >
      {task && (
        <button
          type="button"
          className="toolbar-widget project-widget"
          title={name ? `New thread in ${name}` : "New thread without a project"}
          disabled={disabled}
          onClick={() => newThread(task.repoPath)}
        >
          <span className="project-icon" aria-hidden="true">
            {name ? initials(name) : "–"}
          </span>
          {name || "No project"}
        </button>
      )}
      {task?.branch && (
        <span className="toolbar-widget branch-widget" title="Branch of this thread's worktree">
          <GitBranch size={15} aria-hidden="true" />
          {task.branch}
        </span>
      )}
      <span className="main-toolbar-space" data-tauri-drag-region={titleBar || undefined} />
      <button
        type="button"
        className="toolbar-widget"
        title="New thread (Ctrl+N)"
        disabled={disabled}
        onClick={() => newThread(null)}
      >
        <Plus size={15} aria-hidden="true" />
        New thread
      </button>
    </header>
  );
}
