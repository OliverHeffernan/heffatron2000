import { Children, isValidElement, useContext, type ReactNode } from "react";
import { SentMessages } from "../messages/SentMessageCard";
import { HtmlArtifact } from "./HtmlArtifact";
import { MarkdownContext } from "./context";
import { MermaidDiagram } from "./MermaidDiagram";

type CodeChild = { className?: string; children?: ReactNode };

/** A fenced code block. In assistant replies, some languages are special. */
export function CodeBlock({ children }: { children?: ReactNode }) {
  const { tool, artifacts } = useContext(MarkdownContext);
  const child = Children.toArray(children)[0];
  const language = isValidElement<CodeChild>(child) ? child.props.className : undefined;
  if (artifacts && language === "language-html-artifact") {
    const code = isValidElement<CodeChild>(child) ? child.props.children : "";
    return <HtmlArtifact html={String(code ?? "")} />;
  }
  // Sent to other threads when the turn ends; each message is shown as a card.
  if (artifacts && language === "language-send-message") {
    const code = isValidElement<CodeChild>(child) ? child.props.children : "";
    return <SentMessages code={String(code ?? "")} fallback={<pre>{children}</pre>} />;
  }
  // Everywhere but tool output: replies, your messages and Markdown tabs.
  if (!tool && language === "language-mermaid") {
    const code = isValidElement<CodeChild>(child) ? child.props.children : "";
    return <MermaidDiagram code={String(code ?? "")} fallback={<pre>{children}</pre>} />;
  }
  // The app starts these; each one is shown as its own sub-thread row instead.
  if (artifacts && language === "language-sub-threads") return null;
  // Answered with the secret form below the conversation, never in the chat.
  if (artifacts && language === "language-request-secret") return null;
  // Applied to the window when the turn ends; the chat notes what changed.
  if (artifacts && language === "language-app-actions") return null;
  return <pre>{children}</pre>;
}
