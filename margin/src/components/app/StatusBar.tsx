import { ChevronRight } from "lucide-react";
import { usePendingChord } from "../../lib/keymap";
import { formatKeys } from "../../lib/shortcuts";
import type { Workspace } from "../../lib/workspaces";

/** The strip along the bottom of the window, as in JetBrains IDEs: the navigation mode and
 *  the workspace on screen with its folder, and on the right a key chord being typed. */
export function StatusBar({ mode, workspace }: { mode: string; workspace?: Workspace }) {
  const chord = usePendingChord();
  return (
    <footer className="status-bar">
      <span className="status-bar-mode" role="status" aria-label="Navigation mode">
        {mode.toUpperCase()}
      </span>
      {workspace && (
        <nav className="status-bar-crumbs" aria-label="Workspace location">
          <span>{workspace.name}</span>
          <ChevronRight size={12} aria-hidden="true" />
          <span className="status-bar-title">{workspace.folder}</span>
        </nav>
      )}
      <span className="status-bar-space" />
      {chord.length > 0 && (
        <kbd className="status-bar-chord" aria-live="polite" aria-label="Keys typed so far">
          {formatKeys(chord)}
        </kbd>
      )}
    </footer>
  );
}
