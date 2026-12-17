import { useEffect, useRef, type KeyboardEvent } from "react";
import { answerClose, useCloseRequest, type CloseRequest } from "../../lib/closeGuard";
import "./CloseConfirm.css";

const titles: Record<CloseRequest["what"], [string, string]> = {
  tab: ["Close this tab?", "Close Tab"],
  tabs: ["Close these tabs?", "Close Tabs"],
  workspace: ["Close this workspace?", "Close Workspace"],
};

/** Asks before closing tabs that are busy: a terminal running a program, or a chat in
 *  the middle of a turn. Cancel has focus, so Enter keeps them open. */
export function CloseConfirm() {
  const request = useCloseRequest();
  return request ? <CloseDialog request={request} /> : null;
}

function CloseDialog({ request }: { request: CloseRequest }) {
  const cancelButton = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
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
      answerClose(false);
    } else if (event.key === "Tab") {
      // Focus stays on the two buttons.
      event.preventDefault();
      const next = document.activeElement === cancelButton.current ? closeButton : cancelButton;
      next.current?.focus();
    }
  }
  const [title, action] = titles[request.what];
  const has = (kind: string) => request.reasons.some((reason) => reason.kind === kind);
  return (
    <div className="close-confirm-backdrop" onMouseDown={() => answerClose(false)}>
      <div
        className="close-confirm"
        role="dialog"
        aria-modal="true"
        aria-labelledby="close-confirm-title"
        onMouseDown={(event) => event.stopPropagation()}
        onKeyDown={keydown}
      >
        <h2 id="close-confirm-title">{title}</h2>
        <ul>
          {request.reasons.map(({ text }, index) => (
            <li key={index}>{text[0].toUpperCase() + text.slice(1)}.</li>
          ))}
        </ul>
        <p>
          {has("terminal") && "Closing a terminal stops its program. "}
          {has("chat") && "A closed chat's thread stays in ht2 ls."}
        </p>
        <div className="close-confirm-actions">
          <button ref={cancelButton} type="button" onClick={() => answerClose(false)}>
            Cancel
          </button>
          <button ref={closeButton} type="button" className="danger" onClick={() => answerClose(true)}>
            {action}
          </button>
        </div>
      </div>
    </div>
  );
}
