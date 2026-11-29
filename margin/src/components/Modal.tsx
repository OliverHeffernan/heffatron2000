import { useEffect, useRef, type ReactNode } from "react";
import { X } from "lucide-react";

interface ModalProps {
  title: string;
  close: () => void;
  children: ReactNode;
  className?: string;
  /** Hides the title bar; the title still labels the dialog. */
  minimal?: boolean;
}

export function Modal({ title, close, children, className, minimal = false }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
    ref.current?.querySelector<HTMLElement>("textarea, input")?.focus();
  }, []);
  return (
    <dialog
      ref={ref}
      className={className}
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) close();
      }}
    >
      <div className="modal-body">
        {!minimal && (
          <header className="row between">
            <h2>{title}</h2>
            <button className="icon" aria-label="Close dialog" onClick={close}>
              <X size={17} />
            </button>
          </header>
        )}
        {children}
      </div>
    </dialog>
  );
}
