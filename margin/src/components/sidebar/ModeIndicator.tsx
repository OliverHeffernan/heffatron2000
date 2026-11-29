/** The keyboard navigation mode, at the bottom of the sidebar, as Vim shows it. */
export function ModeIndicator({ mode }: { mode: string }) {
  return (
    <div className="sidebar-mode" role="status" aria-label="Navigation mode">
      -- {mode.toUpperCase()} --
    </div>
  );
}
