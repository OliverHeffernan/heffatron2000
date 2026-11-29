import { Children, createContext, isValidElement, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import Markdown from "react-markdown";
import { Code } from "./Code";
import type { Message } from "../lib/types";
import { parseFileReference, type FileReference } from "../lib/fileReferences";
import { SubThreadRow } from "./SubThreads";
import "./Messages.css";

const insideLink = createContext(false);
const artifactsAllowed = createContext(false);

const themeKeys = ["bg", "panel", "hover", "fg", "muted", "faint", "border", "accent"];

/** The app's theme as CSS variables, so artifacts sit directly on the chat background. */
function themeStyle(): string {
  if (typeof document === "undefined") return "html{color-scheme:dark}";
  const root = document.documentElement;
  const style = getComputedStyle(root);
  const variables = themeKeys.map(key => `--${key}:${style.getPropertyValue(`--${key}`).trim()}`).join(";");
  return `html{color-scheme:${root.dataset.theme === "light" ? "light" : "dark"};${variables}}`;
}

function HtmlArtifact({ html }: { html: string }) {
  const [source, setSource] = useState(false);
  const [height, setHeight] = useState(0);
  const frame = useRef<HTMLIFrameElement>(null);
  // Both the sandbox and the document CSP apply before any generated HTML. Scripts stay
  // blocked; same-origin only lets the app measure the content so the frame grows to fit.
  const document = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'"><meta name="viewport" content="width=device-width,initial-scale=1"><style>${themeStyle()}html{background:transparent;color:var(--fg);font:14px system-ui;overflow:hidden}body{margin:0;overflow-wrap:anywhere}img,svg{max-width:100%}</style>${html}`;
  useEffect(() => {
    const element = frame.current;
    if (!element || source) return;
    let observer: ResizeObserver | undefined;
    const measure = () => {
      const root = element.contentDocument?.documentElement;
      if (!root) return;
      setHeight(root.scrollHeight);
      observer?.disconnect();
      observer = new ResizeObserver(() => setHeight(root.scrollHeight));
      observer.observe(root);
      if (element.contentDocument?.body) observer.observe(element.contentDocument.body);
    };
    element.addEventListener("load", measure);
    measure();
    return () => { element.removeEventListener("load", measure); observer?.disconnect(); };
  }, [document, source]);
  return <section className="html-artifact" aria-label="HTML artifact">
    <button type="button" className="html-artifact-toggle" aria-pressed={source} onClick={() => setSource(!source)}>{source ? "Preview" : "Source"}</button>
    {source ? <pre className="html-artifact-source" tabIndex={0}><Code text={html} language="xml" /></pre>
      : <iframe ref={frame} title="HTML artifact preview" sandbox="allow-same-origin" referrerPolicy="no-referrer" scrolling="no" srcDoc={document} style={{ height: height || 160 }} />}
  </section>;
}

function CodeBlock({ children }: { children?: ReactNode }) {
  const allowed = useContext(artifactsAllowed);
  const child = Children.toArray(children)[0];
  if (allowed && isValidElement<{ className?: string; children?: ReactNode }>(child)
    && child.props.className === "language-html-artifact") {
    return <HtmlArtifact html={String(child.props.children ?? "")} />;
  }
  // The app starts these; each one is shown as its own sub-thread row instead.
  if (allowed && isValidElement<{ className?: string }>(child) && child.props.className === "language-sub-threads") return null;
  return <pre>{children}</pre>;
}

type FileLinks = { worktreePath?: string; openFile?: (reference: FileReference) => void };
export function RichText({ text, tool = false, artifacts = false, worktreePath, openFile }: { text: string; tool?: boolean; artifacts?: boolean } & FileLinks) {
  const reference = (href: string) => worktreePath && openFile ? parseFileReference(href, worktreePath) : null;
  return <artifactsAllowed.Provider value={artifacts && !tool}><div className="markdown"><Markdown skipHtml urlTransform={href => href} components={{
    pre: CodeBlock,
    a: ({ children, href }) => {
      const content = <insideLink.Provider value={true}>{children}</insideLink.Provider>;
      if (/^https?:\/\//i.test(href ?? "")) return <a href={href} target="_blank" rel="noopener noreferrer">{content}</a>;
      const file = reference(href ?? "");
      return file ? <button type="button" className="file-reference" onClick={() => openFile!(file)} title={`Open ${file.path}${file.line ? `:${file.line}` : ""}`}>{content}</button> : <span>{content}</span>;
    },
    img: ({ alt }) => <span className="muted">[Image: {alt || "not loaded"}]</span>,
    code: ({ className, children }) => {
      const linked = useContext(insideLink);
      if (tool) return <Code text={String(children)} language={className?.replace("language-", "") ?? "bash"} />;
      const file = !linked && !className && !String(children).includes("\n") ? reference(String(children)) : null;
      return file ? <button type="button" className="file-reference" onClick={() => openFile!(file)}><code>{children}</code></button> : <code className={className}>{children}</code>;
    },
  }}>{text}</Markdown></div></artifactsAllowed.Provider>;
}

function ToolMessage({ message }: { message: Message }) {
  const changes = message.text.startsWith("File changes: ") ? message.text.slice("File changes: ".length) : null;
  return <article className="tool-call" aria-label="Tool call">
    <time dateTime={message.createdAt}>{new Date(message.createdAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time>
    {message.text.includes("```") ? <RichText text={message.text} tool /> : <pre tabIndex={0}><Code text={changes ?? message.text} language={changes ? "json" : "bash"} /></pre>}
  </article>;
}

/** agent is the display name of the thread's harness, used to label assistant replies. */
export function Messages({ messages, label, demo = false, agent = "Assistant", worktreePath, openFile }: { messages: Message[]; label: string; demo?: boolean; agent?: string } & FileLinks) {
  const groups: Message[][] = [];
  for (const message of messages) {
    const previous = groups.at(-1);
    if (message.role === "tool" && previous?.[0].role === "tool") previous.push(message);
    else groups.push([message]);
  }
  return <div className="messages" role="log" tabIndex={0} aria-label={label} aria-live="polite" aria-relevant="additions text">
    {groups.map(group => group[0].role === "tool" ? <details className="tool-group" key={group[0].id}>
      <summary>{group.length} tool {group.length === 1 ? "call" : "calls"}</summary>
      <div className="tool-calls">{group.map(message => <ToolMessage key={message.id} message={message} />)}</div>
    </details> : group[0].role === "subthread" ? <SubThreadRow key={group[0].id} id={group[0].text} /> : group.map(message => <article className={`message ${message.role}`} key={message.id}>
      <div className="message-label">{message.role === "assistant" ? demo ? "Simulated assistant" : agent : message.role === "user" ? "You" : message.role}
        <time dateTime={message.createdAt}>{new Date(message.createdAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time>
      </div>
      <RichText text={message.text} artifacts={message.role === "assistant"} worktreePath={worktreePath} openFile={openFile} />
    </article>))}
  </div>;
}
