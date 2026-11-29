import { useState } from "react";
import type { NewAttachment } from "../lib/types";

/** A file attached to the draft, read into memory so it can be previewed and sent. */
export interface DraftAttachment {
  id: string;
  name: string;
  mimeType: string;
  size: number;
  /** The file as a data URL, used for image previews and sending. */
  dataUrl: string;
}

const maxFiles = 10;
const maxBytes = 20 * 1024 * 1024;

function readFile(file: File) {
  return new Promise<DraftAttachment>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const draft = {
        id: crypto.randomUUID(),
        name: file.name || "Pasted image",
        mimeType: file.type || "application/octet-stream",
        size: file.size,
        dataUrl: String(reader.result),
      };
      resolve(draft);
    };
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

/** The form the backend saves: the data URL's base64 contents. */
export function toNewAttachment(draft: DraftAttachment): NewAttachment {
  const data = draft.dataUrl.slice(draft.dataUrl.indexOf(",") + 1);
  return { name: draft.name, mimeType: draft.mimeType, data };
}

/** The files attached to a message draft, with the limits the backend enforces. */
export function useAttachments() {
  const [items, setItems] = useState<DraftAttachment[]>([]);
  const [error, setError] = useState("");

  async function add(files: File[]) {
    setError("");
    const tooLarge = files.filter((file) => file.size > maxBytes);
    if (tooLarge.length) {
      setError(`${tooLarge.map((file) => file.name).join(", ")}: larger than 20 MB.`);
    }
    const accepted = files.filter((file) => file.size <= maxBytes);
    try {
      const read = await Promise.all(accepted.map(readFile));
      setItems((previous) => {
        const next = [...previous, ...read];
        if (next.length > maxFiles) setError(`Attach at most ${maxFiles} files to a message.`);
        return next.slice(0, maxFiles);
      });
    } catch (reason) {
      setError(`Could not read the file: ${String(reason)}`);
    }
  }
  const remove = (ids: string[]) => {
    setItems((previous) => previous.filter((item) => !ids.includes(item.id)));
    setError("");
  };
  return { items, error, add, remove };
}
