import { FileText, X } from "lucide-react";
import type { DraftAttachment } from "../../hooks/useAttachments";

interface ComposerAttachmentProps {
  attachment: DraftAttachment;
  remove: () => void;
}

/** A file attached to the draft: an image thumbnail or file icon, its name, and a remove button. */
export function ComposerAttachment({ attachment, remove }: ComposerAttachmentProps) {
  const image = attachment.mimeType.startsWith("image/");
  return (
    <li className="composer-attachment" title={attachment.name}>
      {image && <img src={attachment.dataUrl} alt="" />}
      {!image && <FileText size={14} aria-hidden="true" />}
      <span className="composer-attachment-name">{attachment.name}</span>
      <button type="button" aria-label={`Remove ${attachment.name}`} onClick={remove}>
        <X size={12} aria-hidden="true" />
      </button>
    </li>
  );
}
