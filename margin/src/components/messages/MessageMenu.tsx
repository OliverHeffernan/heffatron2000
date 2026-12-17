import { useLayoutEffect, useRef, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { Copy } from "lucide-react";
import { sentAt } from "../../lib/messageMenu";
import { formatKeys, keysFor, matchesAction } from "../../lib/shortcuts";
import { useConfig } from "../ConfigProvider";
import "./MessageMenu.css";

export interface MessageMenuPosition {
  x: number;
  y: number;
}

interface MessageMenuProps {
  position: MessageMenuPosition;
  createdAt: string;
  text: string;
  close: () => void;
}


/** A chat message's right-click menu in the browser demo, which has no native menus: when it was sent, and what can be done with it.
 *  Escape, Tab, scrolling or a click outside closes it. */
export function MessageMenu({ position, createdAt, text, close }: MessageMenuProps) {
  const element = useRef<HTMLDivElement>(null);
  const { keymap } = useConfig();
  const copy = () => {
    void navigator.clipboard.writeText(text);
    close();
  };
  useLayoutEffect(() => {
    const menu = element.current;
    if (!menu) return;
    // Keep the menu inside the window when opened near an edge.
    const margin = 6;
    const left = Math.min(position.x, window.innerWidth - menu.offsetWidth - margin);
    const top = Math.min(position.y, window.innerHeight - menu.offsetHeight - margin);
    menu.style.left = `${Math.max(margin, left)}px`;
    menu.style.top = `${Math.max(margin, top)}px`;
    menu.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const outside = (event: PointerEvent) => {
      if (!menu.contains(event.target as Node)) close();
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("scroll", close, true);
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("blur", close);
    };
  }, [position]);
  const keydown = (event: KeyboardEvent) => {
    const items = [...element.current!.querySelectorAll<HTMLElement>('[role="menuitem"]')];
    const index = items.indexOf(document.activeElement as HTMLElement);
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step) {
      event.preventDefault();
      items[(index + step + items.length) % items.length]?.focus();
    } else if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      close();
    } else if (matchesAction(event.nativeEvent, keymap, "c", "copy_message")) {
      event.preventDefault();
      copy();
    }
    // Keys belong to the menu while it is open, not to the chat's motions.
    event.stopPropagation();
  };
  return createPortal(
    <div
      ref={element}
      className="message-menu"
      role="menu"
      aria-label="Message actions"
      style={{ left: position.x, top: position.y }}
      onKeyDown={keydown}
      onContextMenu={(event) => event.preventDefault()}
    >
      <div className="message-menu-heading">{sentAt(createdAt)}</div>
      <button role="menuitem" onClick={copy}>
        <Copy size={14} aria-hidden="true" />
        <span>Copy Message</span>
        <kbd>{formatKeys(keysFor(keymap, "copy_message", "c"))}</kbd>
      </button>
    </div>,
    document.body,
  );
}
