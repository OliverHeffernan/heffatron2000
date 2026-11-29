/** The Change brief of a thread without a project, which has no Git history to review. */
export function BriefUnavailable() {
  return (
    <div className="empty">
      <h2>Change brief unavailable</h2>
      <p>
        No project is connected. Git change reviews require a project repository. Chat, files, and
        terminal remain available in this thread’s private scratch folder.
      </p>
    </div>
  );
}
