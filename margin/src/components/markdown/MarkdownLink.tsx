import { useContext, type ReactNode } from "react";
import { InsideLink, MarkdownContext } from "./context";

interface MarkdownLinkProps {
  href?: string;
  children?: ReactNode;
}

/** Web links open in the browser, worktree paths open in Neovim, and anything else is plain text. */
export function MarkdownLink({ href = "", children }: MarkdownLinkProps) {
  const { reference, openFile } = useContext(MarkdownContext);
  const content = <InsideLink.Provider value={true}>{children}</InsideLink.Provider>;
  if (/^https?:\/\//i.test(href)) {
    return (
      <a href={href} target="_blank" rel="noopener noreferrer">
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
