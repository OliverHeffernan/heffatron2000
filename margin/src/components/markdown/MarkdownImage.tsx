import { useEffect, useState } from "react";
import { localImagePath, localImageUrl } from "../../lib/api";
import { useWorkspaceDevice } from "../../lib/device";

/** An image in a message. Image files on the chat's computer, by file:// URL or absolute path,
 *  are shown; images from the web never load, since loading one tells its server you read
 *  the message, so only their description is shown. Click to see it at full width. */
export function MarkdownImage({ src, alt }: { src?: string; alt?: string }) {
  const path = src ? localImagePath(src) : null;
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const device = useWorkspaceDevice();
  useEffect(() => {
    setUrl(null);
    setFailed(false);
    if (!path) return;
    let live = true;
    void localImageUrl(path, device).then((found) => {
      if (!live) return;
      if (found) setUrl(found);
      else setFailed(true);
    });
    return () => {
      live = false;
    };
  }, [path, device]);
  if (!path || failed) return <span className="muted">[Image: {alt || "not loaded"}]</span>;
  if (!url) return <span className="message-image placeholder" aria-hidden="true" />;
  return (
    <button
      type="button"
      className={`message-image markdown-image${expanded ? " expanded" : ""}`}
      title={alt || path}
      aria-expanded={expanded}
      onClick={() => setExpanded((open) => !open)}
    >
      <img src={url} alt={alt ?? ""} onError={() => setFailed(true)} />
    </button>
  );
}
