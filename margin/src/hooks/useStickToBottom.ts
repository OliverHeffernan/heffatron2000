import { useCallback, useLayoutEffect, useRef } from "react";

/** How close to the bottom, in pixels, still counts as reading the latest output. */
const NEAR_BOTTOM = 40;
/** Slack for fractional scroll positions; this close means the view is at the very end. */
const AT_BOTTOM = 2;

/**
 * Keeps a scroll container pinned to its end while its content grows, but only while
 * the reader is at the end. Whether the view is pinned comes from scroll events: moving
 * up unpins it, and coming back within NEAR_BOTTOM of the end pins it again. Content
 * changes never change it, so streamed output leaves a reader who scrolled up where
 * they are. Growth is noticed by observing the container's children, so text streaming
 * into an existing message is followed as well as new messages.
 *
 * `key` identifies what is shown (such as the thread); a new key starts pinned.
 * `pin` scrolls to the end and pins, for when the user sends a message.
 */
export function useStickToBottom<T extends HTMLElement>(enabled: boolean, key?: unknown) {
  const ref = useRef<T>(null);
  const pinned = useRef(true);

  const pin = useCallback(() => {
    pinned.current = true;
    const scroll = ref.current;
    if (scroll) scroll.scrollTop = scroll.scrollHeight;
  }, []);

  useLayoutEffect(() => {
    const scroll = ref.current;
    if (!enabled || !scroll) return;
    let last = scroll.scrollTop;

    const follow = () => {
      if (pinned.current) scroll.scrollTop = scroll.scrollHeight;
    };
    const onScroll = () => {
      const top = scroll.scrollTop;
      const distance = scroll.scrollHeight - scroll.clientHeight - top;
      // At the very end: either the reader went there or content shrank and the
      // browser clamped the position, which still means they are reading the end.
      if (distance <= AT_BOTTOM) pinned.current = true;
      // Any move up away from the end is the reader leaving it, even a small one, so
      // following does not fight them while output streams in.
      else if (top < last) pinned.current = false;
      // Scrolling down to near the end resumes following.
      else if (distance <= NEAR_BOTTOM) pinned.current = true;
      last = top;
    };

    // Children are observed rather than the container's content box, so growth inside
    // them (streamed text, expanding cards, loading images) is seen. The container is
    // observed too, so a pinned view stays at the end when it is resized.
    const resize = new ResizeObserver(follow);
    const observeChildren = () => {
      resize.disconnect();
      resize.observe(scroll);
      for (const child of Array.from(scroll.children)) resize.observe(child);
    };
    const children = new MutationObserver(() => {
      observeChildren();
      follow();
    });

    pin();
    last = scroll.scrollTop;
    observeChildren();
    children.observe(scroll, { childList: true });
    scroll.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      scroll.removeEventListener("scroll", onScroll);
      children.disconnect();
      resize.disconnect();
    };
  }, [enabled, key, pin]);

  return { ref, pin };
}
