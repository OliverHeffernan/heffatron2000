import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { parseFileReference, type FileReference } from "../../lib/fileReferences";
import { CodeBlock } from "./CodeBlock";
import { MarkdownCode } from "./MarkdownCode";
import { MarkdownImage } from "./MarkdownImage";
import { MarkdownLink } from "./MarkdownLink";
import { MarkdownTable } from "./MarkdownTable";
import { MarkdownContext } from "./context";
import "./Markdown.css";

export interface FileLinks {
  worktreePath?: string;
  openFile?: (reference: FileReference) => void;
}

interface RichTextProps extends FileLinks {
  text: string;
  tool?: boolean;
  artifacts?: boolean;
}

const components = {
  pre: CodeBlock,
  a: MarkdownLink,
  img: MarkdownImage,
  code: MarkdownCode,
  table: MarkdownTable,
};
const remarkPlugins = [remarkGfm];

/** GitHub-flavoured Markdown from the agent. Raw HTML is never rendered. */
export function RichText({
  text,
  tool = false,
  artifacts = false,
  worktreePath,
  openFile,
}: RichTextProps) {
  const reference = (href: string) =>
    worktreePath && openFile ? parseFileReference(href, worktreePath) : null;
  const options = { tool, artifacts: artifacts && !tool, reference, openFile };
  return (
    <MarkdownContext.Provider value={options}>
      <div className="markdown">
        <Markdown
          skipHtml
          remarkPlugins={remarkPlugins}
          urlTransform={(href) => href}
          components={components}
        >
          {text}
        </Markdown>
      </div>
    </MarkdownContext.Provider>
  );
}
