import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import type { TabStatus } from "../../lib/tabStatus";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import type { PaneRegion, WidgetTab } from "../../lib/layout";
import { TitlebarSpacer } from "../app/TitlebarSpacer";
import { PaneTab } from "./PaneTab";
import { tabIcon } from "./tabIcons";
import { position } from "./position";

interface PaneFrameProps {
  region: PaneRegion;
  focused: boolean;
  /** A tab is being dragged over this pane's tab bar. */
  dropTarget: boolean;
  enabled: () => boolean;
  focus: () => void;
  select: (tabId: string) => void;
  openMenu: (tabId: string, x: number, y: number) => void;
  label: (item: WidgetTab) => string;
  status: (item: WidgetTab) => TabStatus | undefined;
  drag: PaneDragHandlers;
}

/** A tab just closed or moved away, kept a moment so its handle can shrink away. */
interface LeavingTab {
  item: WidgetTab;
  label: string;
  index: number;
  width: number;
}

/** Tabs that have left `tabs`, measured as they were on screen. */
function useLeavingTabs(tabs: WidgetTab[], label: (item: WidgetTab) => string) {
  const shown = useRef<LeavingTab[]>([]);
  const [leaving, setLeaving] = useState<LeavingTab[]>([]);
  useLayoutEffect(() => {
    const ids = new Set(tabs.map((item) => item.id));
    const gone = shown.current.filter((tab) => !ids.has(tab.item.id));
    if (gone.length && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setLeaving((current) => [...current.filter((tab) => !ids.has(tab.item.id)), ...gone]);
    }
    shown.current = tabs.map((item, index) => ({
      item,
      label: label(item),
      index,
      width: document.getElementById(`tab-${item.id}`)?.offsetWidth ?? 0,
    }));
  });
  const done = (id: string) =>
    setLeaving((current) => current.filter((tab) => tab.item.id !== id));
  return { leaving, done };
}

/** A pane's border and tab bar. Its widgets render separately, positioned over the frame. */
export function PaneFrame(props: PaneFrameProps) {
  const { region, focused, dropTarget, enabled, focus, select, openMenu, drag } = props;
  const { label } = props;
  const pane = region.node;
  const selected = pane.tabs.find((item) => item.id === pane.activeTab);
  const { leaving, done } = useLeavingTabs(pane.tabs, label);
  const handles = pane.tabs.map((item, index) => (
    <PaneTab
      key={item.id}
      pane={pane}
      item={item}
      index={index}
      label={label(item)}
      status={props.status(item)}
      enabled={enabled}
      select={select}
      openMenu={(x, y) => openMenu(item.id, x, y)}
      drag={drag}
    />
  ));
  // Each leaving tab shrinks where it was, so the tabs after it slide into its place.
  for (const tab of [...leaving].sort((a, b) => a.index - b.index)) {
    const Icon = tabIcon(tab.item, tab.label);
    handles.splice(
      Math.min(tab.index, handles.length),
      0,
      <span
        key={`leaving-${tab.item.id}`}
        className="pane-tab-leaving"
        aria-hidden="true"
        style={{ "--from": `${tab.width}px` } as CSSProperties}
        onAnimationEnd={() => done(tab.item.id)}
      >
        <Icon size={13} aria-hidden="true" />
        <span className="pane-tab-label">{tab.label}</span>
      </span>,
    );
  }
  const className = ["pane", focused && "pane-focused", dropTarget && "pane-drop-target"]
    .filter(Boolean)
    .join(" ");
  return (
    <section
      className={className}
      style={position(region)}
      aria-label={`${selected ? label(selected) : "Empty"} pane`}
      data-pane-id={pane.id}
      onFocusCapture={focus}
      onPointerDownCapture={focus}
      onDragOver={(event) => drag.dragOver(event, pane.id, true)}
      onDrop={(event) => drag.drop(event, pane.id, undefined, true)}
    >
      <header
        className="pane-toolbar"
        // Drag the whole tab group from empty tab-bar space, not from its controls.
        onPointerDown={(event) => drag.groupDown(event, pane.id)}
        onPointerMove={drag.groupMove}
        onPointerUp={(event) => drag.groupUp(event)}
        onPointerCancel={(event) => drag.groupUp(event, true)}
        onDragOver={(event) => drag.dragOver(event, pane.id)}
        onDrop={(event) => drag.drop(event, pane.id)}
      >
        <TitlebarSpacer />
        <div
          className={`pane-tabs${pane.tabs.length + leaving.length > 1 ? " pane-tabs-tray" : ""}`}
          role="tablist"
          aria-label="Tabs"
        >
          {handles}
        </div>
      </header>
    </section>
  );
}
