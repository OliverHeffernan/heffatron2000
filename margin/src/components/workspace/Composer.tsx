import {
  useEffect,
  useId,
  useLayoutEffect,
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

/** The tallest the box grows, as a share of the conversation it sits in; past that it scrolls. */
const MAX_HEIGHT_SHARE = 0.45;

const hasFiles = (event: DragEvent) => event.dataTransfer.types.includes("Files");

/** The chat box pinned under a conversation. Files attach with the paperclip button, by
 *  dropping them on the box, or by pasting images. */
export function Composer(props: ComposerProps) {
  const { value, change, submit, disabled, label, sendShortcut = "enter" } = props;
  const { attachments, attach, detach, attachmentError, tools, interrupt } = props;
  const inputId = useId();
  const picker = useRef<HTMLInputElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const [dropping, setDropping] = useState(false);
  const ready = !disabled && (!!value.trim() || attachments.length > 0);

  // Fit the box to its text, up to a share of the conversation's height.
  const fit = () => {
    const box = input.current;
    if (!box) return;
    const host = box.closest("form")?.parentElement;
    const max = host ? host.clientHeight * MAX_HEIGHT_SHARE : Infinity;
    box.style.height = "auto";
    const height = Math.min(box.scrollHeight, max);
    box.style.height = `${height}px`;
    box.style.overflowY = box.scrollHeight > height ? "auto" : "hidden";
  };
  // Runs on every value change, including ones made in code (cleared on send, drafts restored).
  useLayoutEffect(fit, [value]);
  // Rewrapping changes the height, so refit when the conversation is resized.
  useEffect(() => {
    const host = input.current?.closest("form")?.parentElement;
    if (!host) return;
    const observer = new ResizeObserver(() => fit());
    observer.observe(host);
    return () => observer.disconnect();
  }, []);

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
        ref={input}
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
        rows={1}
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
