import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import type { TabStatus } from "../../lib/tabStatus";
import type { PaneDragHandlers } from "../../hooks/usePaneDrag";
import type { PaneRegion, WidgetTab } from "../../lib/layout";
import { reducedMotion } from "../../lib/motion";
import { SidebarButton } from "../app/SidebarButton";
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
  /** A tab's automatic name, which also picks a terminal tab's program icon. */
  label: (item: WidgetTab) => string;
  /** The tab whose name is being edited, if any. */
  renaming: string | null;
  finishRename: (tabId: string, name: string | null) => void;
  status: (item: WidgetTab) => TabStatus | undefined;
  /** Tabs just opened, whose handles grow into the tab bar. */
  entering: ReadonlySet<string>;
  drag: PaneDragHandlers;
}

/** A tab just closed or moved away, kept a moment so its handle can shrink away. */
interface LeavingTab {
  item: WidgetTab;
  label: string;
  program: string;
  index: number;
  width: number;
  /** It was the open tab, so it leaves as the pill it was drawn as. */
  selected: boolean;
}

/** Tabs that have left `tabs`, measured as they were on screen. */
function useLeavingTabs(
  tabs: WidgetTab[],
  activeTab: string | null,
  label: (item: WidgetTab) => string,
) {
  const shown = useRef<LeavingTab[]>([]);
  const [leaving, setLeaving] = useState<LeavingTab[]>([]);
  useLayoutEffect(() => {
    const ids = new Set(tabs.map((item) => item.id));
    const gone = shown.current.filter((tab) => !ids.has(tab.item.id));
    if (gone.length && !reducedMotion()) {
      setLeaving((current) => [...current.filter((tab) => !ids.has(tab.item.id)), ...gone]);
    }
    shown.current = tabs.map((item, index) => ({
      item,
      label: item.name || label(item),
      program: label(item),
      index,
      width: document.getElementById(`tab-${item.id}`)?.offsetWidth ?? 0,
      selected: item.id === activeTab,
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
  const { leaving, done } = useLeavingTabs(pane.tabs, pane.activeTab, label);
  const handles = pane.tabs.map((item, index) => (
    <PaneTab
      key={item.id}
      pane={pane}
      item={item}
      index={index}
      label={item.name || label(item)}
      program={label(item)}
      renaming={props.renaming === item.id}
      finishRename={(name) => props.finishRename(item.id, name)}
      status={props.status(item)}
      entering={props.entering.has(item.id)}
      enabled={enabled}
      select={select}
      openMenu={(x, y) => openMenu(item.id, x, y)}
      drag={drag}
    />
  ));
  // Each leaving tab shrinks where it was, so the tabs after it slide into its place.
  for (const tab of [...leaving].sort((a, b) => a.index - b.index)) {
    const Icon = tabIcon(tab.item, tab.program);
    handles.splice(
      Math.min(tab.index, handles.length),
      0,
      <span
        key={`leaving-${tab.item.id}`}
        className={`pane-tab-leaving${tab.selected ? " pane-tab-leaving-selected" : ""}`}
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
      aria-label={`${selected ? selected.name || label(selected) : "Empty"} pane`}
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
        {/* The top-left pane's first tab is where the "inside" layout keeps it. */}
        {region.x < 0.01 && region.y < 0.01 && <SidebarButton />}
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
