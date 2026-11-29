/** Images are never loaded from agent output; only their description is shown. */
export function MarkdownImage({ alt }: { alt?: string }) {
  return <span className="muted">[Image: {alt || "not loaded"}]</span>;
}
