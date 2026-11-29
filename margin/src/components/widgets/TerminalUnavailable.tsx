import type { FileReference } from "../../lib/fileReferences";

/** Shown in the browser demo, which has no shell or filesystem. */
export function TerminalUnavailable({ file }: { file?: FileReference }) {
  return (
    <div className="empty compact">
      <h2>{file ? "Neovim requires the desktop app" : "Native terminal unavailable"}</h2>
      {file && (
        <p>
          {file.path}:{file.line ?? 1}
        </p>
      )}
      <p>
        The browser demo has no shell or local filesystem access. Open heffatron2000’s desktop app
        to use a real terminal.
      </p>
      <p>
        A native terminal runs outside the agent’s sandbox and can change files without agent
        approval.
      </p>
    </div>
  );
}
