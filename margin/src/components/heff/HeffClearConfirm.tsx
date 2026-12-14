import { useEffect, useRef, type KeyboardEvent } from "react";

interface HeffClearConfirmProps {
  cancel: () => void;
  confirm: () => void;
}

/** The only way Heff's context is cleared: the user confirms here, whether they or Heff
 *  asked. Cancel has focus, so Enter keeps the conversation. */
export function HeffClearConfirm({ cancel, confirm }: HeffClearConfirmProps) {
  const cancelButton = useRef<HTMLButtonElement>(null);
  const clearButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const previous = document.activeElement;
    cancelButton.current?.focus();
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
    };
  }, []);
  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
    } else if (event.key === "Tab") {
      // Focus stays on the two buttons.
      event.preventDefault();
      const next = document.activeElement === cancelButton.current ? clearButton : cancelButton;
      next.current?.focus();
    }
  }
  return (
    <div className="heff-confirm-backdrop" onMouseDown={cancel}>
      <div
        className="heff-confirm"
        role="dialog"
        aria-modal="true"
        aria-labelledby="heff-confirm-title"
        onMouseDown={(event) => event.stopPropagation()}
        onKeyDown={keydown}
      >
        <h2 id="heff-confirm-title">Are you sure you want to clear Heff's context?</h2>
        <p>Heff forgets this conversation, its agent session and the terminals it opened.</p>
        <div className="heff-confirm-actions">
          <button ref={cancelButton} type="button" onClick={cancel}>
            Cancel
          </button>
          <button ref={clearButton} type="button" className="danger" onClick={confirm}>
            Clear
          </button>
        </div>
      </div>
    </div>
  );
}
