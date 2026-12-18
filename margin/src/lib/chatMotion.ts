import type { ChatMotion } from "./shortcuts";

/** Runs a CHAT-mode motion on a chat widget. Searches go to its ChatSearch box. */
export function chatMotion(motion: ChatMotion, host: HTMLElement, scroll: HTMLElement) {
  const search = (detail: { open: boolean; backward: boolean }) =>
    host
      .querySelector(".chat-search-host")
      ?.dispatchEvent(new CustomEvent("chatsearch", { detail }));
  const page = scroll.clientHeight;
  const by = (top: number) => scroll.scrollBy({ top, behavior: "smooth" });
  // Line steps jump straight there: smooth short steps judder while j is held.
  const style = getComputedStyle(scroll);
  const line = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.5 || 24;
  /** Puts the next or previous message's top at the top of the view. */
  const message = (step: 1 | -1) => {
    const top = scroll.getBoundingClientRect().top;
    const offsets = [...host.querySelectorAll<HTMLElement>(".messages .message:not(.message .message)")].map(
      (item) => item.getBoundingClientRect().top - top,
    );
    const next = step > 0 ? offsets.find((offset) => offset > 1) : offsets.filter((offset) => offset < -1).pop();
    if (next !== undefined) by(next);
  };
  switch (motion) {
    case "chat_down":
      return scroll.scrollBy({ top: line });
    case "chat_up":
      return scroll.scrollBy({ top: -line });
    case "chat_page_down":
      return by(page * 0.9);
    case "chat_page_up":
      return by(-page * 0.9);
    case "chat_next_message":
      return message(1);
    case "chat_previous_message":
      return message(-1);
    case "chat_half_down":
      return by(page / 2);
    case "chat_half_up":
      return by(-page / 2);
    case "chat_top":
      return scroll.scrollTo({ top: 0, behavior: "smooth" });
    case "chat_bottom":
      return scroll.scrollTo({ top: scroll.scrollHeight, behavior: "smooth" });
    case "chat_search":
      return search({ open: true, backward: false });
    case "chat_search_backward":
      return search({ open: true, backward: true });
    case "chat_next_match":
      return search({ open: false, backward: false });
    case "chat_previous_match":
      return search({ open: false, backward: true });
  }
}
