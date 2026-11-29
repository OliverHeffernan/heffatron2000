import { createContext } from "react";
import type { FileReference } from "../../lib/fileReferences";

export interface MarkdownOptions {
  /** Tool output: code is highlighted as shell and artifacts are never rendered. */
  tool: boolean;
  /** Assistant replies may include `html-artifact` blocks that render as previews. */
  artifacts: boolean;
  /** The file a link or inline code points to inside the thread's worktree, if any. */
  reference: (href: string) => FileReference | null;
  openFile?: (reference: FileReference) => void;
}

export const MarkdownContext = createContext<MarkdownOptions>({
  tool: false,
  artifacts: false,
  reference: () => null,
});

/** Inside a link, inline code is part of the link text, not a file reference of its own. */
export const InsideLink = createContext(false);
