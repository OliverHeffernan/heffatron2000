import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import {
  Bot,
  Check,
  ChevronRight,
  CircleAlert,
  Clock,
  Folder,
  FolderPlus,
  GitBranch,
  GitCommitHorizontal,
  GitPullRequest,
  Globe,
  Info,
  LoaderCircle,
  MessageCircleQuestion,
  MessageSquare,
  Minus,
  PanelLeft,
  Plus,
  ShieldAlert,
  SquareTerminal,
  X,
  type LucideIcon,
} from "lucide-react";
import { openLink } from "../../lib/browser";
import type { MenuEntry } from "../../lib/contextMenu";
import {
  clickEvent,
  clickItem,
  lazyTooltip,
  openMenu,
  type Interactive,
  type Part,
  type Segment,
  type Tooltip,
} from "../../lib/luaUi";

/** The icons a segment can name; any other icon is a Nerd Font glyph. */
const icons: Record<string, LucideIcon> = {
  "chevron-right": ChevronRight,
  folder: Folder,
  "folder-plus": FolderPlus,
  plus: Plus,
  minus: Minus,
  "panel-left": PanelLeft,
  "git-branch": GitBranch,
  "git-commit": GitCommitHorizontal,
  "git-pull-request": GitPullRequest,
  spinner: LoaderCircle,
  question: MessageCircleQuestion,
  "shield-alert": ShieldAlert,
  "circle-alert": CircleAlert,
  info: Info,
  terminal: SquareTerminal,
  message: MessageSquare,
  globe: Globe,
  bot: Bot,
  check: Check,
  x: X,
  clock: Clock,
};

/** A theme colour name as its CSS variable; "#rrggbb" as it is. */
const color = (value: string | null) => (value ? (value.startsWith("#") ? value : `var(--${value})`) : undefined);

function Icon({ name, size, fg }: { name: string; size: number; fg?: string }) {
  // A status dot, as the sidebar's workspaces show.
  if (name === "dot") return <span className="seg-dot" style={{ background: fg }} aria-hidden="true" />;
  const Lucide = icons[name];
  if (!Lucide) {
    return (
      <span className="seg-glyph" style={{ color: fg }} aria-hidden="true">
        {name}
      </span>
    );
  }
  return (
    <Lucide
      size={size}
      className={name === "spinner" ? "spin" : undefined}
      style={fg ? { color: fg } : undefined}
      aria-hidden="true"
    />
  );
}


/** Keeps a tooltip open while the pointer is over something it opened: the hover card
 *  around it, or a tooltip of a row inside it. */
export interface TipHold {
  enter: () => void;
  leave: () => void;
}
export const TipParent = createContext<TipHold | null>(null);
/** The app's own entries, such as the sidebar's Rename and Close, that a Lua menu inside
 *  goes under; a right click on an item without a menu shows them alone. */
export const MenuBefore = createContext<MenuEntry[] | null>(null);

/** How long the pointer rests before a tooltip opens, and is away before it closes. */
const OPEN_DELAY = 350;
const CLOSE_DELAY = 150;
const TIP_GAP = 6;

/** A rich tooltip beside its item: above it in the lower half of the window, else below. */
function TipCard({ tooltip, anchor, hold, select }: { tooltip: Tooltip; anchor: HTMLElement; hold: TipHold; select: (id: string) => void }) {
  const [shown, setShown] = useState<Tooltip | null>(tooltip.kind === "lazy" ? null : tooltip);
  const [error, setError] = useState<string | null>(null);
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (tooltip.kind !== "lazy") return setShown(tooltip);
    let live = true;
    lazyTooltip(tooltip.id)
      .then((value) => live && setShown(value))
      .catch((failure) => live && setError(String(failure)));
    return () => void (live = false);
  }, [tooltip]);
  useLayoutEffect(() => {
    const el = card.current;
    if (!el) return;
    const place = () => {
      const rect = anchor.getBoundingClientRect();
      const height = el.offsetHeight;
      const width = el.offsetWidth;
      const above = rect.top + rect.height / 2 > window.innerHeight / 2;
      const top = above ? rect.top - height - TIP_GAP : rect.bottom + TIP_GAP;
      el.style.top = `${Math.max(TIP_GAP, Math.min(top, window.innerHeight - height - TIP_GAP))}px`;
      el.style.left = `${Math.max(TIP_GAP, Math.min(rect.left, window.innerWidth - width - TIP_GAP))}px`;
      el.dataset.placed = "";
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(el);
    return () => observer.disconnect();
  }, [anchor, shown, error]);
  const empty = shown?.kind === "rows" && shown.rows.length === 0;
  if ((!shown && !error) || empty) return null;
  return createPortal(
    <TipParent.Provider value={hold}>
      <div ref={card} role="tooltip" className="workspace-info seg-tooltip" onPointerEnter={hold.enter} onPointerLeave={hold.leave}>
        {error ? (
          <div className="thread-info-row seg-error">{error}</div>
        ) : shown?.kind === "text" ? (
          <div className="thread-info-row">{shown.text}</div>
        ) : shown?.kind === "rows" ? (
          <CardRows rows={shown.rows} select={select} />
        ) : null}
      </div>
    </TipParent.Provider>,
    document.body,
  );
}

/** What a part or row does with the pointer: its tooltip (text as the native title, rows
 *  as a hover card), its on_click, and its menu on a right click. */
function useItem(item: Interactive, select: (id: string) => void) {
  const parent = useContext(TipParent);
  const before = useContext(MenuBefore);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const rich = item.tooltip && item.tooltip.kind !== "text" ? item.tooltip : null;
  const cancel = () => window.clearTimeout(timer.current);
  const close = () => {
    cancel();
    timer.current = window.setTimeout(() => setAnchor(null), CLOSE_DELAY);
  };
  // The item sits inside whatever opened it, which sees the pointer itself; its tooltip
  // card does not, so the card passes the pointer on to keep the chain open.
  const card: TipHold = {
    enter: () => {
      cancel();
      parent?.enter();
    },
    leave: () => {
      close();
      parent?.leave();
    },
  };
  const { click, menu, thread, link } = item;
  const clickable = click !== null || thread !== null || link !== null;
  const props = {
    title: item.tooltip?.kind === "text" ? item.tooltip.text : undefined,
    onPointerEnter: rich
      ? (event: { currentTarget: HTMLElement }) => {
          const target = event.currentTarget;
          cancel();
          if (!anchor) timer.current = window.setTimeout(() => setAnchor(target), OPEN_DELAY);
        }
      : undefined,
    onPointerLeave: rich ? close : undefined,
    onClick: clickable
      ? (event: MouseEvent) => {
          event.preventDefault();
          event.stopPropagation();
          setAnchor(null);
          if (click !== null) clickItem(click, clickEvent(event));
          else if (thread !== null) select(thread);
          else openLink(link!, event);
        }
      : undefined,
    onAuxClick:
      click !== null
        ? (event: MouseEvent) => {
            if (event.button !== 1) return;
            event.preventDefault();
            event.stopPropagation();
            clickItem(click, clickEvent(event));
          }
        : undefined,
    onContextMenu:
      menu !== null || (click !== null && !before)
        ? (event: MouseEvent) => {
            event.preventDefault();
            event.stopPropagation();
            setAnchor(null);
            if (menu !== null) void openMenu(menu, event.clientX, event.clientY, before ?? []);
            else clickItem(click!, clickEvent(event));
          }
        : undefined,
  };
  const popover = rich && anchor ? <TipCard tooltip={rich} anchor={anchor} hold={card} select={select} /> : null;
  return { props, popover, active: click !== null || menu !== null || rich !== null };
}

/** One part: its icon, then its text and nested parts, in its colours and look. */
function PartView({ part, size, select }: { part: Part; size: number; select: (id: string) => void }) {
  const { props, popover, active } = useItem(part, select);
  const fg = color(part.fg);
  const bg = color(part.bg);
  // A button's icon is the size of the app's own icon buttons.
  const iconSize = part.style === "button" ? 16 : part.small ? size - 1 : size;
  const icon = part.icon ? <Icon name={part.icon} size={iconSize} fg={fg} /> : null;
  const content: ReactNode = (
    <>
      {part.text}
      {part.parts.map((child, index) => (
        <PartView key={index} part={child} size={size} select={select} />
      ))}
    </>
  );
  // A bare icon sits in the row like the built-in ones do.
  if (icon && !part.text && !part.parts.length && !part.style && !bg && !part.tooltip && !active && !part.link && !part.thread)
    return icon;
  const style: CSSProperties = { color: fg, background: bg };
  if (part.style === "badge" && fg) style.borderColor = `color-mix(in srgb, ${fg} 45%, transparent)`;
  if (part.bold) style.fontWeight = 600;
  const className = [
    "seg-part",
    // "button" is a square icon button, like the sidebar header's; seg-button is any clickable part.
    part.style && (part.style === "button" ? "seg-icon-button" : `seg-${part.style}`),
    part.style === "mode" && "status-bar-mode",
    part.style === "badge" && "thread-info-pr-state",
    part.small && "seg-small",
    part.grow && "seg-grow",
    icon && (part.text || part.parts.length) && "seg-with-icon",
  ]
    .filter(Boolean)
    .join(" ");
  if (part.style === "keys") {
    return (
      <>
        <kbd className={`status-bar-chord ${className}`} style={style} aria-live="polite" {...props}>
          {icon}
          {content}
        </kbd>
        {popover}
      </>
    );
  }
  if (part.link && part.click === null) {
    return (
      <>
        <a href={part.link} className={className} style={style} {...props}>
          {icon}
          {content}
        </a>
        {popover}
      </>
    );
  }
  if (part.thread || part.click !== null) {
    return (
      <>
        <button
          type="button"
          className={`seg-button ${part.click !== null ? "seg-clickable " : ""}${className}`}
          style={style}
          // An icon alone is named by its tooltip text, for screen readers.
          aria-label={!part.text && !part.parts.length && part.tooltip?.kind === "text" ? part.tooltip.text : undefined}
          {...props}
        >
          {icon}
          {content}
        </button>
        {popover}
      </>
    );
  }
  return (
    <>
      <span className={className} style={style} role={part.style === "mode" ? "status" : undefined} {...props}>
        {icon}
        {content}
      </span>
      {popover}
    </>
  );
}

function BarSegment({ segment, select }: { segment: Segment; select: (id: string) => void }) {
  const { props, popover } = useItem(segment, select);
  const parts = segment.parts.map((part, at) => <PartView key={at} part={part} size={12} select={select} />);
  const clickable = segment.click !== null || segment.thread !== null || segment.link !== null;
  return (
    <>
      {clickable ? (
        <button type="button" className="status-bar-segment seg-button seg-clickable" {...props}>
          {parts}
        </button>
      ) : (
        <span className="status-bar-segment" {...props}>
          {parts}
        </span>
      )}
      {popover}
    </>
  );
}

/** The status bar's segments, from one edge: the right side's first segment is right-most. */
export function BarSegments({ segments, side, select }: { segments: Segment[]; side: "left" | "right"; select: (id: string) => void }) {
  const list = side === "right" ? [...segments].reverse() : segments;
  return (
    <>
      {list.map((segment, index) =>
        segment.error ? (
          <span key={index} className="seg-error" title={segment.error}>
            {segment.error}
          </span>
        ) : (
          <BarSegment key={index} segment={segment} select={select} />
        ),
      )}
    </>
  );
}

function Row({ row, select }: { row: Segment; select: (id: string) => void }) {
  const { props, popover } = useItem(row, select);
  if (row.error) {
    return (
      <div className="thread-info-row seg-error" title={row.error}>
        {row.error}
      </div>
    );
  }
  const parts = row.parts.map((part, index) => <PartView key={index} part={part} size={13} select={select} />);
  if (row.style === "heading") {
    return (
      <>
        <div className="thread-info-heading" {...props}>
          {parts}
        </div>
        {popover}
      </>
    );
  }
  const className = [
    "thread-info-row",
    row.style === "code" && "seg-row-code",
    row.indent && "seg-row-indent",
    row.separator && "seg-row-separator",
  ]
    .filter(Boolean)
    .join(" ");
  if (row.thread || row.link || row.click !== null) {
    return (
      <>
        <button type="button" className={`thread-info-sub ${row.separator ? "seg-row-separator" : ""}`} {...props}>
          {parts}
        </button>
        {popover}
      </>
    );
  }
  return (
    <>
      <div className={className} {...props}>
        {parts}
      </div>
      {popover}
    </>
  );
}

/** A card's rows. A heading starts a section, like the chat card's sub-threads, whose
 *  rows that open a thread are listed under it. */
export function CardRows({ rows, select }: { rows: Segment[]; select: (id: string) => void }) {
  const out: ReactNode[] = [];
  for (let index = 0; index < rows.length; index++) {
    const row = rows[index];
    if (row.style !== "heading" || row.error) {
      out.push(<Row key={index} row={row} select={select} />);
      continue;
    }
    const items: Segment[] = [];
    while (rows[index + 1]?.thread && !rows[index + 1].error) items.push(rows[++index]);
    out.push(
      <div key={index} className={`thread-info-subs${row.separator ? " seg-row-separator" : ""}`}>
        <Row row={row} select={select} />
        {items.length > 0 && (
          <ul>
            {items.map((item, at) => (
              <li key={at}>
                <Row row={item} select={select} />
              </li>
            ))}
          </ul>
        )}
      </div>,
    );
  }
  return <>{out}</>;
}
