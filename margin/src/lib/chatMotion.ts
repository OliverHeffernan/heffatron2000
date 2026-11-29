import type { ChatMotion } from "./shortcuts";

/** Runs a CHAT-mode motion on a chat widget. Searches go to its ChatSearch box. */
export function chatMotion(motion: ChatMotion, host: HTMLElement, scroll: HTMLElement) {
  const search = (detail: { open: boolean; backward: boolean }) =>
    host
      .querySelector(".chat-search-host")
      ?.dispatchEvent(new CustomEvent("chatsearch", { detail }));
  const page = scroll.clientHeight;
  const by = (top: number) => scroll.scrollBy({ top, behavior: "smooth" });
  switch (motion) {
    case "chat_down":
      return by(Math.max(80, page * 0.65));
    case "chat_up":
      return by(-Math.max(80, page * 0.65));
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
