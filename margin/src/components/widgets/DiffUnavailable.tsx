/** The full diff pane when the thread has no project repository to compare. */
export function DiffUnavailable() {
  return (
    <div className="diff-pane pane-scroll empty">
      <h2>Full diff unavailable</h2>
      <p>
        No project is connected. Git comparisons require a project repository. Chat, files, and
        terminal remain available in this thread’s private scratch folder.
      </p>
    </div>
  );
}
