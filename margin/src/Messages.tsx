import { Children, createContext, isValidElement, useContext, useState, type ReactNode } from "react";
import Markdown from "react-markdown";
import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import diff from "highlight.js/lib/languages/diff";
import json from "highlight.js/lib/languages/json";
import typescript from "highlight.js/lib/languages/typescript";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import xml from "highlight.js/lib/languages/xml";
import type { Message } from "./types";
import { parseFileReference, type FileReference } from "./fileReferences";
import "./Messages.css";

for (const [name, language] of Object.entries({ bash, diff, json, typescript, python, rust, xml })) hljs.registerLanguage(name, language);
hljs.registerAliases(["js", "javascript", "jsx", "tsx"], { languageName: "typescript" });
const insideLink = createContext(false);
const artifactsAllowed = createContext(false);

function Code({ text, language }: { text: string; language: string }) {
  const supported = hljs.getLanguage(language) ? language : "plaintext";
  // highlight.js escapes source text before producing its own span-only markup.
  return supported === "plaintext" ? <code>{text}</code> : <code dangerouslySetInnerHTML={{ __html: hljs.highlight(text, { language: supported }).value }} />;
}

function HtmlArtifact({ html }: { html: string }) {
  const [source, setSource] = useState(false);
  // Both the empty sandbox and the document CSP apply before any generated HTML.
  // Never grant same-origin or scripts: this frame shares no app/native authority.
  const document = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'"><meta name="viewport" content="width=device-width,initial-scale=1"><style>html{color-scheme:light;background:#fff;color:#171817;font:14px system-ui}body{margin:16px;overflow-wrap:anywhere}img,svg{max-width:100%}</style>${html}`;
  return <section className="html-artifact" aria-label="HTML artifact">
    <header className="html-artifact-header">
      <span>HTML artifact</span>
      <div role="group" aria-label="Artifact view">
        <button type="button" aria-pressed={!source} onClick={() => setSource(false)}>Preview</button>
        <button type="button" aria-pressed={source} onClick={() => setSource(true)}>Source</button>
      </div>
    </header>
    {source ? <pre className="html-artifact-source" tabIndex={0}><Code text={html} language="xml" /></pre>
      : <div className="html-artifact-preview"><iframe title="HTML artifact preview" sandbox="" referrerPolicy="no-referrer" srcDoc={document} /></div>}
    <footer>Isolated HTML & CSS · scripts and network access blocked</footer>
  </section>;
}

function CodeBlock({ children }: { children?: ReactNode }) {
  const allowed = useContext(artifactsAllowed);
  const child = Children.toArray(children)[0];
  if (allowed && isValidElement<{ className?: string; children?: ReactNode }>(child)
    && child.props.className === "language-html-artifact") {
    return <HtmlArtifact html={String(child.props.children ?? "")} />;
  }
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

export function Messages({ messages, label, demo = false, worktreePath, openFile }: { messages: Message[]; label: string; demo?: boolean } & FileLinks) {
  const groups: Message[][] = [];
  for (const message of messages) {
    const previous = groups.at(-1);
    if (message.role === "tool" && previous?.[0].role === "tool") previous.push(message);
    else groups.push([message]);
  }
  return <div className="messages" role="log" aria-label={label} aria-live="polite" aria-relevant="additions text">
    {groups.map(group => group[0].role === "tool" ? <details className="tool-group" key={group[0].id}>
      <summary>{group.length} tool {group.length === 1 ? "call" : "calls"}</summary>
      <div className="tool-calls">{group.map(message => <ToolMessage key={message.id} message={message} />)}</div>
    </details> : group.map(message => <article className={`message ${message.role}`} key={message.id}>
      <div className="message-label">{message.role === "assistant" ? demo ? "Simulated assistant" : "Codex" : message.role === "user" ? "You" : message.role}
        <time dateTime={message.createdAt}>{new Date(message.createdAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time>
      </div>
      <RichText text={message.text} artifacts={message.role === "assistant"} worktreePath={worktreePath} openFile={openFile} />
    </article>))}
  </div>;
}
