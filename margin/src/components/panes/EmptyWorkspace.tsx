/** A workspace whose every pane was closed. The workspace itself stays open. */
export function EmptyWorkspace({ addTab }: { addTab: () => void }) {
  return (
    <div className="pane-workspace-empty">
      <button aria-label="New tab" onClick={addTab}>
        New terminal <kbd>⌘T / Ctrl+T</kbd>
      </button>
      <p className="caption">
        Run <code>ht2</code> in a terminal to turn it into a chat.
      </p>
    </div>
  );
}
