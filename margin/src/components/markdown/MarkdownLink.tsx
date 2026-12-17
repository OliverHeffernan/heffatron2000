import { useContext, type ReactNode } from "react";
import { isLocalPage, openLink } from "../../lib/browser";
import { InsideLink, MarkdownContext } from "./context";

interface MarkdownLinkProps {
  href?: string;
  children?: ReactNode;
}

/** Web links and file:// links to HTML pages open in a browser tab (Cmd+click: the user's own browser), worktree paths open in Neovim, and anything else is plain text. */
export function MarkdownLink({ href = "", children }: MarkdownLinkProps) {
  const { reference, openFile } = useContext(MarkdownContext);
  const content = <InsideLink.Provider value={true}>{children}</InsideLink.Provider>;
  if (/^https?:\/\//i.test(href) || isLocalPage(href)) {
    return (
      <a
        href={href}
        target="_blank"
        rel="noopener noreferrer"
        title={isLocalPage(href) ? `${href}\nClick to open in a browser tab` : `${href}\nClick to open in a browser tab, Cmd+click in your browser`}
        onClick={(event) => {
          event.preventDefault();
          openLink(href, event);
        }}
      >
        {content}
      </a>
    );
  }
  const file = reference(href);
  if (!file) return <span>{content}</span>;
  const line = file.line ? `:${file.line}` : "";
  return (
    <button
      type="button"
      className="file-reference"
      onClick={() => openFile!(file)}
      title={`Open ${file.path}${line}`}
    >
      {content}
    </button>
  );
}
