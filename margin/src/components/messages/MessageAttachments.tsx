import { useEffect, useState } from "react";
import { FileText, Image } from "lucide-react";
import { attachmentImageUrl } from "../../lib/api";
import { useWorkspaceDevice } from "../../lib/device";
import type { Attachment } from "../../lib/types";

const isImage = (attachment: Attachment) => attachment.mimeType.startsWith("image/");

/** An attached image shown in the message; click to see it at full width. */
function AttachedImage({ attachment, fallback }: { attachment: Attachment; fallback: () => void }) {
  const [url, setUrl] = useState<string | null>(null);
  const [expanded, setExpanded] = useState(false);
  const device = useWorkspaceDevice();
  useEffect(() => {
    let live = true;
    void attachmentImageUrl(attachment.path, attachment.mimeType, device).then((found) => {
      if (!live) return;
      if (found) setUrl(found);
      else fallback();
    });
    return () => {
      live = false;
    };
  }, [attachment.path, attachment.mimeType, device, fallback]);
  if (!url) return <div className="message-image placeholder" aria-hidden="true" />;
  return (
    <button
      type="button"
      className={`message-image${expanded ? " expanded" : ""}`}
      title={attachment.name}
      aria-expanded={expanded}
      onClick={() => setExpanded((open) => !open)}
    >
      <img src={url} alt={attachment.name} onError={fallback} />
    </button>
  );
}

/** The files sent with a message: images inline, other files (and unreadable images) as chips. */
export function MessageAttachments({ attachments }: { attachments: Attachment[] }) {
  const [unreadable, setUnreadable] = useState<ReadonlySet<string>>(() => new Set());
  const [fallbacks] = useState(() => new Map<string, () => void>());
  const fallbackFor = (path: string) => {
    let fallback = fallbacks.get(path);
    if (!fallback) {
      fallback = () => setUnreadable((paths) => new Set(paths).add(path));
      fallbacks.set(path, fallback);
    }
    return fallback;
  };
  const images = attachments.filter((a) => isImage(a) && !unreadable.has(a.path));
  const files = attachments.filter((a) => !isImage(a) || unreadable.has(a.path));
  return (
    <>
      {images.length > 0 && (
        <div className="message-images">
          {images.map((attachment) => (
            <AttachedImage
              key={attachment.path}
              attachment={attachment}
              fallback={fallbackFor(attachment.path)}
            />
          ))}
        </div>
      )}
      {files.length > 0 && (
        <ul className="message-attachments" aria-label="Attachments">
          {files.map((attachment) => {
            const Icon = isImage(attachment) ? Image : FileText;
            return (
              <li key={attachment.path} title={attachment.path}>
                <Icon size={13} aria-hidden="true" />
                <span>{attachment.name}</span>
              </li>
            );
          })}
        </ul>
      )}
    </>
  );
}
