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
  const file = !linked && !className && !text.includes("\n") ? reference(text) : null;
  if (!file) return <code className={className}>{children}</code>;
  return (
    <button type="button" className="file-reference" onClick={() => openFile!(file)}>
      <code>{children}</code>
    </button>
  );
}
