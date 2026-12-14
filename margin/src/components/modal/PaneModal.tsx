import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { X } from "lucide-react";
import "./PaneModal.css";

interface PaneModalProps {
  /** Shown in the header and used as the dialog's accessible name. */
  title: ReactNode;
  /** Details under the title, such as a status. */
  subtitle?: ReactNode;
  /** Buttons before Close in the header. */
  actions?: ReactNode;
  /** Asks to close: the modal fades out, then this runs. */
  onClose: () => void;
  className?: string;
  /** Changing it, for new content in the same modal, focuses that content again. */
  contentKey?: string;
  children: ReactNode;
}

/** How long the closing fade lasts; matches PaneModal.css. */
const closeMs = 140;
const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const focusable =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** A modal confined to the positioned element it is rendered in, such as a pane: a
 *  blurred scrim covers only that element and the panel sits inset within it. Tab stays
 *  inside the panel, Esc or a click on the scrim closes it, and focus returns to where it
 *  was. Everything outside that element stays usable; the owner should make its own
 *  content behind the modal inert. */
export function PaneModal(props: PaneModalProps) {
  const { title, subtitle, actions, onClose, className, contentKey, children } = props;
  const panel = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [closing, setClosing] = useState(false);
  const close = useRef(onClose);
  close.current = onClose;
  const timer = useRef<number | undefined>(undefined);
  // Read while rendering, before the owner makes its content behind the modal inert.
  const [previous] = useState(() =>
    document.activeElement instanceof HTMLElement ? document.activeElement : null,
  );

  /** Fades out, then reports the close; further calls while fading do nothing. */
  const requestClose = () => {
    if (timer.current !== undefined) return;
    if (reducedMotion()) {
      timer.current = 0;
      close.current();
      return;
    }
    setClosing(true);
    timer.current = window.setTimeout(() => close.current(), closeMs);
  };

  useLayoutEffect(() => {
    const element = panel.current;
    if (!element) return;
    const first =
      element.querySelector<HTMLElement>(".composer textarea:not([disabled])") ??
      element.querySelector<HTMLElement>(focusable);
    (first ?? element).focus({ preventScroll: true });
    return () => {
      window.clearTimeout(timer.current);
      // Only when focus was still in the modal: a click into another pane keeps its focus.
      const inside = !document.activeElement || document.activeElement === document.body ||
        element.contains(document.activeElement);
      // After the owner's content behind the modal stops being inert.
      if (inside) {
        requestAnimationFrame(() => {
          if (previous?.isConnected) previous.focus({ preventScroll: true });
        });
      }
    };
  }, []);

  const firstContentKey = useRef(contentKey);
  useEffect(() => {
    const element = panel.current;
    if (!element || contentKey === firstContentKey.current) return;
    firstContentKey.current = undefined;
    const active = document.activeElement;
    if (active && active !== document.body && !element.contains(active)) return;
    (element.querySelector<HTMLElement>(".composer textarea:not([disabled])") ?? element).focus({
      preventScroll: true,
    });
  }, [contentKey]);

  return (
    <div className={`pane-modal-layer${closing ? " pane-modal-closing" : ""}`}>
      <div className="pane-modal-scrim" aria-hidden="true" onMouseDown={requestClose} />
      <div
        ref={panel}
        className={`pane-modal${className ? ` ${className}` : ""}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={(event) => {
          if (event.key === "Escape" && !event.defaultPrevented) {
            event.preventDefault();
            event.stopPropagation();
            requestClose();
            return;
          }
          if (event.key !== "Tab") return;
          // Keep Tab inside the panel, wrapping at either end.
          const items = [...event.currentTarget.querySelectorAll<HTMLElement>(focusable)].filter(
            (item) => item.offsetParent !== null,
          );
          if (!items.length) return;
          const first = items[0];
          const last = items[items.length - 1];
          const active = document.activeElement;
          if (event.shiftKey && (active === first || active === event.currentTarget)) {
            event.preventDefault();
            last.focus();
          } else if (!event.shiftKey && active === last) {
            event.preventDefault();
            first.focus();
          }
        }}
      >
        <header className="pane-modal-header">
          <div className="pane-modal-heading">
            <h2 id={titleId} className="pane-modal-title">
              {title}
            </h2>
            {subtitle && <div className="pane-modal-subtitle">{subtitle}</div>}
          </div>
          <div className="pane-modal-actions">
            {actions}
            <button
              type="button"
              className="icon"
              aria-label="Close"
              title="Close (Esc)"
              onClick={requestClose}
            >
              <X size={16} aria-hidden="true" />
            </button>
          </div>
        </header>
        <div className="pane-modal-content">{children}</div>
      </div>
    </div>
  );
}
