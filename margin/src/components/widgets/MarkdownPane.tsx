import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useWorkspaceDevice } from "../../lib/device";
import { errorText } from "../../lib/format";
import type { FileReference } from "../../lib/fileReferences";
import { RichText } from "../markdown/RichText";

/** How often an open tab checks its file for changes; unchanged files cost one stat. */
const POLL_MS = 1000;

interface MarkdownPaneProps {
  /** The file, by its full path. */
  path: string;
  /** A link to another file: Markdown opens in this tab, anything else in Neovim. */
  openFile: (reference: FileReference, folder: string) => void;
}

/** A Markdown file rendered as the chat renders replies, with Mermaid diagrams and
 *  highlighted code, and drawn again whenever the file is saved. */
export default function MarkdownPane({ path, openFile }: MarkdownPaneProps) {
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const modified = useRef<number | null>(null);
  const folder = path.replace(/[\\/][^\\/]*$/, "");
  const device = useWorkspaceDevice();

  useEffect(() => {
    modified.current = null;
    setText(null);
    setError(null);
    let alive = true;
    let timer = 0;
    const check = async () => {
      try {
        const file = await api.readMarkdown(path, modified.current, device);
        if (!alive) return;
        if (file) {
          modified.current = file.modified;
          setText(file.text);
        }
        setError(null);
      } catch (failure) {
        if (!alive) return;
        // Read again once it is back, such as after a save that replaced the file.
        modified.current = null;
        setError(errorText(failure));
      }
      if (alive) timer = window.setTimeout(check, POLL_MS);
    };
    void check();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [path, device]);

  return (
    <div className="markdown-pane" tabIndex={0}>
      <div className="markdown-pane-path" title={path}>
        {/* Clipped from the left so the file name stays visible; the path reads left to right. */}
        <bdi>{path}</bdi>
      </div>
      {error && <p className="markdown-pane-error">{error}</p>}
      {text === null && !error && <p className="caption">Loading…</p>}
      {text !== null && (
        <article className="markdown-pane-body">
          <RichText
            text={text}
            worktreePath={folder}
            openFile={(reference) => openFile(reference, folder)}
          />
        </article>
      )}
    </div>
  );
}
