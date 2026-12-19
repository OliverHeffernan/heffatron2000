import { useContext, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { Folder } from "lucide-react";
import { SelectThread } from "../../lib/allTasks";
import { useRendered } from "../../lib/luaUi";
import { useThreadInfo } from "../../lib/threadInfo";
import { CardRows, TipParent } from "../app/Segments";
import { ThreadInfoRows } from "../info/ThreadInfoPanel";
import "../info/ThreadInfoPanel.css";

/** The card's width beside the sidebar; matches the CSS. */
const width = 248;
/** Space between the card and the sidebar, and the least between it and the window's edge. */
const gap = 6;

interface WorkspaceInfoProps {
  id: string;
  /** The workspace's own ID, whose rows init.lua's heffatron.ui.workspace_tooltip drew. */
  workspaceId: string;
  folder: string;
  /** The device the folder is on. */
  device: string | undefined;
  /** A thread in the workspace is working, so its folder is checked again every so often. */
  busy: boolean;
  /** The hovered or focused row. */
  row: HTMLElement;
  /** The pointer moved onto the card, or off it. */
  enter: () => void;
  leave: () => void;
}

/** A hovered workspace's folder with the thread info panel's branch, changes and pull
 *  request, beside the sidebar next to the row. Never takes focus. */
export function WorkspaceInfo({ id, workspaceId, folder, device, busy, row, enter, leave }: WorkspaceInfoProps) {
  const info = useThreadInfo(folder, busy, device);
  const rows = useRendered()?.workspaceTooltips[workspaceId];
  const select = useContext(SelectThread);
  const card = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = card.current;
    if (!el) return;
    const place = () => {
      const anchor = row.getBoundingClientRect();
      const sidebar = (row.closest(".sidebar") ?? row).getBoundingClientRect();
      const right = !!row.closest(".on-right");
      const height = el.offsetHeight;
      const top = Math.max(gap, Math.min(anchor.top, window.innerHeight - height - gap));
      const left = right ? sidebar.left - gap - width : sidebar.right + gap;
      // A native browser page draws above all of the app, so a card beside the sidebar
      // over one would be hidden. It goes over the sidebar instead, under the row, as it
      // does when there is no room beside the sidebar.
      const hidden =
        left < gap ||
        left + width > window.innerWidth - gap ||
        [...document.querySelectorAll(".browser-surface")].some((surface) => {
          const r = surface.getBoundingClientRect();
          return (
            r.width > 1 && r.height > 1 &&
            left < r.right && left + width > r.left && top < r.bottom && top + height > r.top
          );
        });
      if (!hidden) {
        el.classList.remove("inside");
        el.style.left = `${left}px`;
        el.style.top = `${top}px`;
        el.style.width = "";
      } else {
        el.classList.add("inside");
        el.style.left = `${sidebar.left + gap}px`;
        el.style.width = `${Math.max(0, sidebar.width - 2 * gap)}px`;
        const inner = el.offsetHeight;
        const below = anchor.bottom + 2;
        el.style.top = `${
          below + inner <= window.innerHeight - gap ? below : Math.max(gap, anchor.top - inner - 2)
        }px`;
      }
      el.dataset.placed = "";
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(el);
    window.addEventListener("resize", place);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [row]);

  // init.lua's function returned no rows: nothing to show.
  if (rows && !rows.length) return null;
  return createPortal(
    <div
      ref={card}
      id={id}
      role="tooltip"
      className="workspace-info"
      onPointerEnter={enter}
      onPointerLeave={leave}
    >
      {rows ? (
        // A row's own tooltip keeps this card open while the pointer is on it.
        <TipParent.Provider value={{ enter, leave }}>
          <CardRows rows={rows} select={select} />
        </TipParent.Provider>
      ) : (
        <>
          <div className="thread-info-row" title={folder}>
            <Folder size={13} aria-hidden="true" />
            <span className="workspace-info-folder">{folder}</span>
          </div>
          <ThreadInfoRows info={info} />
        </>
      )}
    </div>,
    document.body,
  );
}
