/** The main area when the sidebar has no threads to show. */
export function Welcome({ archived }: { archived: boolean }) {
  return (
    <div className="welcome empty">
      <div className="empty-mark">/h</div>
      <span className="eyebrow">Make a change. Understand it.</span>
      {archived && <h1>No archived threads</h1>}
      {!archived && (
        <h1>
          Your work, with room
          <br />
          for the reasoning.
        </h1>
      )}
      <p>
        Point heffatron2000 at a Git project and start a task with your existing local agent CLI.
        Come back to a change brief, a conversation beside the diff, and evidence you can inspect.
      </p>
      <p className="start-shortcut">
        Press <kbd>⌘ N</kbd> or <kbd>Ctrl N</kbd> to start a task.
      </p>
      <p className="caption">Local worktrees · Windows & macOS · No new agent harness</p>
    </div>
  );
}
