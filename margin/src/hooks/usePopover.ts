import { useLayoutEffect, type RefObject } from "react";

const margin = 8;
const gap = 4;

/** Places `panel` below `anchor`, or above it when there is more room there, inside the window. */
function place(panel: HTMLElement, anchor: DOMRect) {
  const width = Math.min(Math.max(anchor.width, 280), window.innerWidth - margin * 2);
  const below = Math.max(0, window.innerHeight - anchor.bottom - gap - margin);
  const above = Math.max(0, anchor.top - gap - margin);
  const upwards = below < 240 && above > below;
  const left = Math.min(anchor.left, window.innerWidth - width - margin);
  const top = upwards
    ? anchor.top - gap - Math.min(panel.scrollHeight, above)
    : anchor.bottom + gap;
  panel.style.width = `${Math.max(0, width)}px`;
  panel.style.maxHeight = `${upwards ? above : below}px`;
  panel.style.left = `${Math.max(margin, left)}px`;
  panel.style.top = `${Math.max(margin, top)}px`;
}

/** While `open`, shows `popup` in the top layer next to `trigger`, keeps it placed as things
 *  move, and calls `dismiss` on a pointer press outside `root`. */
export function usePopover(
  open: boolean,
  refs: {
    root: RefObject<HTMLElement | null>;
    trigger: RefObject<HTMLElement | null>;
    popup: RefObject<HTMLElement | null>;
  },
  dismiss: () => void,
) {
  const { root, trigger, popup } = refs;
  useLayoutEffect(() => {
    if (!open || !popup.current || !trigger.current) return;
    const panel = popup.current;
    // The native top layer escapes overflow/containment in tiled panes and
    // remains above a modal dialog without moving outside its focus scope.
    panel.showPopover?.();
    const position = () => {
      const anchor = trigger.current?.getBoundingClientRect();
      if (anchor) place(panel, anchor);
    };
    position();
    window.addEventListener("resize", position);
    window.addEventListener("scroll", position, true);
    const observer = new ResizeObserver(position);
    observer.observe(trigger.current);
    observer.observe(panel);
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) dismiss();
    };
    document.addEventListener("pointerdown", outside, true);
    return () => {
      panel.hidePopover?.();
      observer.disconnect();
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", position, true);
      document.removeEventListener("pointerdown", outside, true);
    };
  }, [open]);
}
