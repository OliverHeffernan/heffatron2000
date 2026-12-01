import {
  useId,
  useRef,
  useState,
  type ClipboardEvent,
  type DragEvent,
  type ReactNode,
} from "react";
import { Paperclip, Send, Square } from "lucide-react";
import type { DraftAttachment } from "../../hooks/useAttachments";
import { matchesShortcut } from "../../lib/shortcuts";
import { ComposerAttachment } from "./ComposerAttachment";

interface ComposerProps {
  value: string;
  change: (value: string) => void;
  submit: () => void;
  disabled: boolean;
  label: string;
  sendShortcut?: string;
  attachments: DraftAttachment[];
  attach: (files: File[]) => void;
  detach: (id: string) => void;
  attachmentError?: string;
  /** Controls shown beside the attach button, such as the model picker. */
  tools?: ReactNode;
  /** Shown while the agent works: stops its turn. */
  interrupt?: () => void;
}

const hasFiles = (event: DragEvent) => event.dataTransfer.types.includes("Files");

/** The chat box pinned under a conversation. Files attach with the paperclip button, by
 *  dropping them on the box, or by pasting images. */
export function Composer(props: ComposerProps) {
  const { value, change, submit, disabled, label, sendShortcut = "enter" } = props;
  const { attachments, attach, detach, attachmentError, tools, interrupt } = props;
  const inputId = useId();
  const picker = useRef<HTMLInputElement>(null);
  const [dropping, setDropping] = useState(false);
  const ready = !disabled && (!!value.trim() || attachments.length > 0);

  const dragOver = (event: DragEvent) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
    setDropping(true);
  };
  const dragLeave = (event: DragEvent<HTMLFormElement>) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropping(false);
  };
  const drop = (event: DragEvent) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    setDropping(false);
    attach([...event.dataTransfer.files]);
  };
  const paste = (event: ClipboardEvent) => {
    const images = [...event.clipboardData.files].filter((file) => file.type.startsWith("image/"));
    if (!images.length) return;
    // Keep any text that was copied with the image.
    if (!event.clipboardData.types.includes("text/plain")) event.preventDefault();
    attach(images);
  };

  return (
    <form
      className={dropping ? "composer dropping" : "composer"}
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) submit();
      }}
      onDragEnter={dragOver}
      onDragOver={dragOver}
      onDragLeave={dragLeave}
      onDrop={drop}
    >
      <label className="sr-only" htmlFor={inputId}>
        {label}
      </label>
      <textarea
        id={inputId}
        placeholder={label}
        value={value}
        onChange={(event) => change(event.target.value)}
        onPaste={paste}
        onKeyDown={(event) => {
          const send = matchesShortcut(event.nativeEvent, sendShortcut);
          if (!send || event.nativeEvent.isComposing) return;
          event.preventDefault();
          if (!event.repeat && ready) submit();
        }}
        rows={3}
      />
      {attachments.length > 0 && (
        <ul className="composer-attachments" aria-label="Attachments">
          {attachments.map((attachment) => (
            <ComposerAttachment
              key={attachment.id}
              attachment={attachment}
              remove={() => detach(attachment.id)}
            />
          ))}
        </ul>
      )}
      {attachmentError && (
        <p className="caption composer-attachment-error" role="alert">
          {attachmentError}
        </p>
      )}
      <div className="row composer-actions">
        <div className="composer-tools">
          <button
            type="button"
            className="composer-attach"
            aria-label="Attach files"
            title="Attach files"
            onClick={() => picker.current?.click()}
          >
            <Paperclip size={13} aria-hidden="true" />
          </button>
          {tools}
        </div>
        <input
          ref={picker}
          type="file"
          multiple
          hidden
          onChange={(event) => {
            attach([...(event.target.files ?? [])]);
            event.target.value = "";
          }}
        />
        <div className="composer-send">
          {interrupt && (
            <button
              type="button"
              className="danger composer-round"
              aria-label="Interrupt"
              title="Interrupt"
              onClick={interrupt}
            >
              <Square size={12} aria-hidden="true" />
            </button>
          )}
          <button
            className="primary composer-round"
            disabled={!ready}
            type="submit"
            aria-label="Send"
          >
            <Send size={13} />
          </button>
        </div>
      </div>
    </form>
  );
}
