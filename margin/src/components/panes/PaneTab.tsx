import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import type { Pane, WidgetTab } from "../../lib/layout";
import type { TabStatus } from "../../lib/tabStatus";
import { tabIcon, useFavicons } from "./tabIcons";

interface PaneTabProps {
  pane: Pane;
  item: WidgetTab;
  index: number;
  /** The name shown: the user's, else the automatic one. */
  label: string;
  /** The automatic name, which picks a terminal tab's program icon. */
  program: string;
  /** Its name is being edited. */
  renaming: boolean;
  /** Ends editing: the new name, empty for the automatic one, or null to keep it. */
  finishRename: (name: string | null) => void;
  status?: TabStatus;
  /** Just opened: the handle grows from nothing to its width. */
  entering?: boolean;
  enabled: () => boolean;
  select: (tabId: string) => void;
  openMenu: (x: number, y: number) => void;
  drag: PaneDragHandlers;
}

/** The index of the tab arrow keys, Home or End move to, or -1 for other keys. */
function arrowTarget(event: KeyboardEvent, index: number, count: number) {
  switch (event.key) {
    case "ArrowRight":
      return (index + 1) % count;
    case "ArrowLeft":
      return (index + count - 1) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return -1;
  }
}

const statusText: Record<TabStatus, string> = {
  working: "Working",
  attention: "Needs you",
  failed: "Failed",
  done: "Finished",
};

/** Three pulsing dots while working; otherwise a coloured dot. */
function TabIndicator({ status }: { status: TabStatus }) {
  return (
    <span className={`tab-indicator tab-${status}`} role="img" aria-label={statusText[status]}>
      {status === "working" ? (
        <>
          <i />
          <i />
          <i />
        </>
      ) : (
        <i />
      )}
    </span>
  );
}

/** One tab in a pane's tab bar. Right-click or Shift+F10 opens its menu; drag it to move it. */
export function PaneTab({
  pane,
  item,
  index,
  label,
  program,
  renaming,
  finishRename,
  status,
  entering,
  enabled,
  select,
  openMenu,
  drag,
}: PaneTabProps) {
  useFavicons();
  // A terminal tab is named after its program, so the name picks its icon.
  const Icon = tabIcon(item, program);
  const selected = item.id === pane.activeTab;
  // `entering` arrives a render after the tab mounts, still before the first paint: measure
  // the full width then, and grow to it from nothing.
  const button = useRef<HTMLButtonElement>(null);
  const [growTo, setGrowTo] = useState<number | null>(null);
  useLayoutEffect(() => {
    if (entering && button.current) setGrowTo(button.current.offsetWidth);
  }, [entering]);
  // Enter or Escape in the name field hands focus back to the tab; clicking away does not.
  const refocus = useRef(false);
  useEffect(() => {
    if (renaming || !refocus.current) return;
    refocus.current = false;
    button.current?.focus();
  }, [renaming]);
  if (renaming) {
    return (
      <RenameField
        icon={<Icon size={13} aria-hidden="true" />}
        initial={item.name ?? ""}
        placeholder={program}
        finish={(name, keyboard) => {
          refocus.current = keyboard;
          finishRename(name);
        }}
      />
    );
  }
  return (
    <button
      ref={button}
      className={growTo !== null ? "pane-tab-entering" : undefined}
      style={growTo !== null ? ({ "--to": `${growTo}px` } as CSSProperties) : undefined}
      onAnimationEnd={(event) => {
        if (event.target === event.currentTarget) setGrowTo(null);
      }}
      id={`tab-${item.id}`}
      role="tab"
      aria-selected={selected}
      aria-controls={`widget-${item.id}`}
      tabIndex={selected ? 0 : -1}
      title={`${item.file?.path ?? label}${status ? ` · ${statusText[status]}` : ""}`}
      aria-haspopup="menu"
      aria-keyshortcuts="Shift+F10"
      onClick={() => select(item.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        event.stopPropagation();
        openMenu(event.clientX, event.clientY);
      }}
      onKeyDown={(event) => {
        if (!enabled()) return;
        if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
          event.preventDefault();
          event.stopPropagation();
          const rect = event.currentTarget.getBoundingClientRect();
          openMenu(rect.left, rect.bottom);
          return;
        }
        const next = arrowTarget(event, index, pane.tabs.length);
        if (next < 0) return;
        event.preventDefault();
        select(pane.tabs[next].id);
        document.getElementById(`tab-${pane.tabs[next].id}`)?.focus();
      }}
      onPointerDown={(event) => drag.tabDown(event, item.id)}
      onPointerMove={drag.tabMove}
      onPointerUp={(event) => drag.tabUp(event)}
      onPointerCancel={(event) => drag.tabUp(event, true)}
      onDragOver={(event) => drag.dragOver(event, pane.id)}
      onDrop={(event) => {
        // Dropping on a tab's right half places the dragged tab after it.
        const rect = event.currentTarget.getBoundingClientRect();
        const after = event.clientX > rect.left + rect.width / 2;
        drag.drop(event, pane.id, after ? pane.tabs[index + 1]?.id : item.id);
      }}
    >
      <Icon size={13} aria-hidden="true" />
      <span className="pane-tab-label">{label}</span>
      {status && <TabIndicator status={status} />}
    </button>
  );
}

/** The tab's name as a text field, in the tab's place. Empty restores the automatic name. */
function RenameField(props: {
  icon: ReactNode;
  initial: string;
  placeholder: string;
  finish: (name: string | null, keyboard: boolean) => void;
}) {
  const [value, setValue] = useState(props.initial || props.placeholder);
  const done = useRef(false);
  const finish = (name: string | null, keyboard: boolean) => {
    if (done.current) return;
    done.current = true;
    props.finish(name, keyboard);
  };
  // Leaving the automatic name as it was keeps it automatic, so it still follows the page
  // title or running program.
  const named = () => (value === props.placeholder && !props.initial ? "" : value);
  return (
    <span className="pane-tab-rename" onPointerDown={(event) => event.stopPropagation()}>
      {props.icon}
      <input
        aria-label="Tab name"
        value={value}
        placeholder={props.placeholder}
        size={Math.max(value.length, props.placeholder.length, 6)}
        spellCheck={false}
        autoFocus
        onFocus={(event) => event.currentTarget.select()}
        onChange={(event) => setValue(event.target.value)}
        onBlur={() => finish(named(), false)}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            finish(named(), true);
          } else if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            finish(null, true);
          }
        }}
      />
    </span>
  );
}
