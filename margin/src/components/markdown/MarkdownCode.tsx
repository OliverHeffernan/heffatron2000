import { useContext, type ReactNode } from "react";
import { Code } from "../Code";
import { InsideLink, MarkdownContext } from "./context";

interface MarkdownCodeProps {
  className?: string;
  children?: ReactNode;
}

/** Inline code, or the code inside a fenced block. A lone worktree path becomes a link. */
export function MarkdownCode({ className, children }: MarkdownCodeProps) {
  const { tool, reference, openFile } = useContext(MarkdownContext);
  const linked = useContext(InsideLink);
  const text = String(children);
  if (tool) {
    const language = className?.replace("language-", "") ?? "bash";
    return <Code text={text} language={language} />;
  }
  // Only fenced blocks carry a language class; known languages are highlighted.
  const fenced = className?.startsWith("language-") ? className.slice("language-".length) : "";
  if (fenced) return <Code text={text.replace(/\n$/, "")} language={fenced} />;
  const file = !linked && !className && !text.includes("\n") ? reference(text) : null;
  if (!file) return <code className={className}>{children}</code>;
  return (
    <button type="button" className="file-reference" onClick={() => openFile!(file)}>
      <code>{children}</code>
    </button>
  );
}
