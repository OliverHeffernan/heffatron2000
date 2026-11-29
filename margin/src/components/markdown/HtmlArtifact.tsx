import { useEffect, useRef, useState } from "react";
import { Code } from "../Code";
import "./HtmlArtifact.css";

const themeKeys = ["bg", "panel", "hover", "fg", "muted", "faint", "border", "accent"];

/** The app's theme as CSS variables, so artifacts sit directly on the chat background. */
function themeStyle(): string {
  if (typeof document === "undefined") return "html{color-scheme:dark}";
  const root = document.documentElement;
  const style = getComputedStyle(root);
  const variables = themeKeys
    .map((key) => `--${key}:${style.getPropertyValue(`--${key}`).trim()}`)
    .join(";");
  const scheme = root.dataset.theme === "light" ? "light" : "dark";
  return `html{color-scheme:${scheme};${variables}}`;
}

// Both the sandbox and the document CSP apply before any generated HTML. Scripts stay
// blocked; same-origin only lets the app measure the content so the frame grows to fit.
const policy =
  "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; " +
  "base-uri 'none'; form-action 'none'";
const baseStyle =
  "html{background:transparent;color:var(--fg);font:14px system-ui;overflow:hidden}" +
  "body{margin:0;overflow-wrap:anywhere}img,svg{max-width:100%}";

function artifactDocument(html: string) {
  return (
    `<!doctype html><meta charset="utf-8">` +
    `<meta http-equiv="Content-Security-Policy" content="${policy}">` +
    `<meta name="viewport" content="width=device-width,initial-scale=1">` +
    `<style>${themeStyle()}${baseStyle}</style>${html}`
  );
}

/** Self-contained HTML from an assistant reply, previewed in a script-free sandbox. */
export function HtmlArtifact({ html }: { html: string }) {
  const [source, setSource] = useState(false);
  const [height, setHeight] = useState(0);
  const frame = useRef<HTMLIFrameElement>(null);
  const document = artifactDocument(html);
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
    return () => {
      element.removeEventListener("load", measure);
      observer?.disconnect();
    };
  }, [document, source]);
  return (
    <section className="html-artifact" aria-label="HTML artifact">
      <button
        type="button"
        className="html-artifact-toggle"
        aria-pressed={source}
        onClick={() => setSource(!source)}
      >
        {source ? "Preview" : "Source"}
      </button>
      {source && (
        <pre className="html-artifact-source" tabIndex={0}>
          <Code text={html} language="xml" />
        </pre>
      )}
      {!source && (
        <iframe
          ref={frame}
          title="HTML artifact preview"
          sandbox="allow-same-origin"
          referrerPolicy="no-referrer"
          scrolling="no"
          srcDoc={document}
          style={{ height: height || 160 }}
        />
      )}
    </section>
  );
}
