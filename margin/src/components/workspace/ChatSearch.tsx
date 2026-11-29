import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import "./ChatSearch.css";

type Request = { open: boolean; backward: boolean };

/** Text inside a closed group, such as collapsed tool calls, is not shown and not searched. */
function collapsed(node: Text) {
  const closed = node.parentElement?.closest("details:not([open])");
  return !!closed && !closed.querySelector(":scope > summary")?.contains(node);
}

/** Vim-style search through a chat: `/` and `?` open the prompt, `n` and `N` repeat
 *  the last search. A match is shown by selecting it. The search is
 *  case-insensitive unless the query contains a capital letter. */
export function ChatSearch() {
  const host = useRef<HTMLDivElement>(null);
  const [prompt, setPrompt] = useState<"/" | "?" | null>(null);
  const [query, setQuery] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  const last = useRef<{ query: string; backward: boolean } | null>(null);
  const messages = () =>
    host.current?.closest(".workspace")?.querySelector<HTMLElement>(".messages") ?? null;

  function run(text: string, backward: boolean) {
    const root = messages();
    const scroll = root?.closest<HTMLElement>(".workspace-scroll");
    if (!root || !scroll) return;
    const sensitive = /[A-Z]/.test(text);
    const needle = sensitive ? text : text.toLowerCase();
    const ranges: Range[] = [];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (
      let node = walker.nextNode() as Text | null;
      node;
      node = walker.nextNode() as Text | null
    ) {
      if (collapsed(node)) continue;
      const haystack = sensitive ? node.data : node.data.toLowerCase();
      for (
        let at = haystack.indexOf(needle);
        at >= 0;
        at = haystack.indexOf(needle, at + needle.length)
      ) {
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + needle.length);
        if (range.getClientRects().length) ranges.push(range);
      }
    }
    const label = `${backward ? "?" : "/"}${text}`;
    if (!ranges.length) {
      setStatus(`Pattern not found: ${text}`);
      return;
    }
    // Search from the current match, or from the visible part of the chat.
    const selection = window.getSelection();
    const cursor =
      selection?.rangeCount && root.contains(selection.anchorNode) ? selection.getRangeAt(0) : null;
    const view = scroll.getBoundingClientRect();
    const after = (range: Range) =>
      cursor
        ? range.compareBoundaryPoints(Range.START_TO_START, cursor) > 0
        : range.getBoundingClientRect().top >= view.top;
    const before = (range: Range) =>
      cursor
        ? range.compareBoundaryPoints(Range.START_TO_START, cursor) < 0
        : range.getBoundingClientRect().top < view.bottom;
    let index = backward ? ranges.map(before).lastIndexOf(true) : ranges.findIndex(after);
    let wrapped = "";
    if (index < 0) {
      index = backward ? ranges.length - 1 : 0;
      wrapped = backward ? " · hit TOP, continuing at BOTTOM" : " · hit BOTTOM, continuing at TOP";
    }
    const range = ranges[index];
    selection?.removeAllRanges();
    selection?.addRange(range);
    const rect = range.getBoundingClientRect();
    scroll.scrollBy({ top: rect.top - view.top - view.height / 2, behavior: "smooth" });
    setStatus(`${label}  [${index + 1}/${ranges.length}]${wrapped}`);
  }

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const listener = (event: Event) => {
      const { open, backward } = (event as CustomEvent<Request>).detail;
      if (open) {
        setQuery("");
        setStatus(null);
        setPrompt(backward ? "?" : "/");
        return;
      }
      // n repeats the last search's direction; N reverses it.
      if (!last.current) {
        setStatus("No previous search");
        return;
      }
      run(last.current.query, last.current.backward !== backward);
    };
    element.addEventListener("chatsearch", listener);
    return () => element.removeEventListener("chatsearch", listener);
  }, []);
  useEffect(() => {
    if (!status) return;
    const timeout = window.setTimeout(() => setStatus(null), 4000);
    return () => window.clearTimeout(timeout);
  }, [status]);

  const close = () => {
    setPrompt(null);
    messages()?.focus({ preventScroll: true });
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    // An empty query repeats the last one, as in Vim.
    const text = query || last.current?.query || "";
    const backward = prompt === "?";
    close();
    if (!text) return;
    last.current = { query: text, backward };
    run(text, backward);
  };
  const cancelOnEscape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    close();
  };
  return (
    <div className="chat-search-host" ref={host}>
      {prompt && (
        <form className="chat-search" onSubmit={submit}>
          <span aria-hidden="true">{prompt}</span>
          <input
            autoFocus
            aria-label={prompt === "?" ? "Search chat backward" : "Search chat"}
            value={query}
            spellCheck={false}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={cancelOnEscape}
            onBlur={() => setPrompt(null)}
          />
        </form>
      )}
      {!prompt && status && (
        <div className="chat-search chat-search-status" role="status">
          {status}
        </div>
      )}
    </div>
  );
}
