import { useEffect, useRef } from "react";

export interface MenuPosition {
  paneId: string;
  tabId: string;
  x: number;
  y: number;
}

interface TabMenuProps {
  menu: MenuPosition;
  taskId: string;
  enabled: () => boolean;
  /** Closes the menu and returns focus to its tab. */
  dismiss: () => void;
  /** Closes the menu without moving focus, when a dialog takes over. */
  hide: () => void;
  closeTab: () => void;
}

/** A tab's right-click menu. Escape, Tab or a click outside dismisses it. */
export function TabMenu({ menu, taskId, enabled, dismiss, hide, closeTab }: TabMenuProps) {
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    element.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const outside = (event: PointerEvent) => {
      if (!element.current?.contains(event.target as Node)) dismiss();
    };
    const keydown = (event: KeyboardEvent) => {
      // A dialog opened after the menu owns its own Escape/Tab handling.
      if (!enabled()) {
        hide();
        return;
      }
      if (event.key === "Escape" || event.key === "Tab") {
        event.preventDefault();
        event.stopPropagation();
        dismiss();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", keydown, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", keydown, true);
    };
  }, [menu]);
  return (
    <div
      ref={element}
      id={`tab-menu-${taskId}`}
      className="pane-tab-menu"
      role="menu"
      aria-label="Tab actions"
      style={{ left: menu.x, top: menu.y }}
      onContextMenu={(event) => event.preventDefault()}
    >
      <button
        role="menuitem"
        onKeyDown={(event) => {
          // The only item keeps focus when arrowing through the menu.
          if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
            event.preventDefault();
            event.currentTarget.focus();
          }
        }}
        onClick={() => {
          if (enabled()) closeTab();
        }}
      >
        Close tab
      </button>
    </div>
  );
}
