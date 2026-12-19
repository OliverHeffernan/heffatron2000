import { useContext } from "react";
import { ChevronRight } from "lucide-react";
import { SelectThread } from "../../lib/allTasks";
import { useRendered } from "../../lib/luaUi";
import { usePendingChord } from "../../lib/keymap";
import { formatKeys } from "../../lib/shortcuts";
import type { Workspace } from "../../lib/workspaces";
import { BarSegments } from "./Segments";

/** The strip along the top of the window on macOS that holds the window buttons, when
 *  heffatron.titlebar.layout is "band": init.lua's `heffatron.titlebar` left, center and
 *  right segments, drawn like the status bar's. Empty space drags the window. */
export function TitleBand() {
  const rendered = useRendered();
  const select = useContext(SelectThread);
  const bar = rendered?.titlebar;
  return (
    <header className="title-band" data-tauri-drag-region>
      <span className="title-band-side" data-tauri-drag-region>
        {bar && <BarSegments segments={bar.left} side="left" select={select} />}
      </span>
      <span className="title-band-center" data-tauri-drag-region>
        {bar && <BarSegments segments={bar.center} side="left" select={select} />}
      </span>
      <span className="title-band-side title-band-right" data-tauri-drag-region>
        {bar && <BarSegments segments={bar.right} side="right" select={select} />}
      </span>
    </header>
  );
}

/** The strip along the bottom of the window, as in JetBrains IDEs: the navigation mode and
 *  the workspace on screen with its folder, and on the right a key chord being typed.
 *  init.lua's `heffatron.statusbar` draws it; the built-in one shows until it has. */
export function StatusBar({ mode, workspace }: { mode: string; workspace?: Workspace }) {
  const chord = usePendingChord();
  const rendered = useRendered();
  const select = useContext(SelectThread);
  if (rendered) {
    return (
      <footer className="status-bar">
        <BarSegments segments={rendered.statusbar.left} side="left" select={select} />
        <span className="status-bar-space" />
        <BarSegments segments={rendered.statusbar.right} side="right" select={select} />
      </footer>
    );
  }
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
