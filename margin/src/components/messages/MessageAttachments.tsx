import { FileText, Image } from "lucide-react";
import type { Attachment } from "../../lib/types";

/** The files sent with a message. */
export function MessageAttachments({ attachments }: { attachments: Attachment[] }) {
  return (
    <ul className="message-attachments" aria-label="Attachments">
      {attachments.map((attachment) => {
        const Icon = attachment.mimeType.startsWith("image/") ? Image : FileText;
        return (
          <li key={attachment.path} title={attachment.path}>
            <Icon size={13} aria-hidden="true" />
            <span>{attachment.name}</span>
          </li>
        );
      })}
    </ul>
  );
}
