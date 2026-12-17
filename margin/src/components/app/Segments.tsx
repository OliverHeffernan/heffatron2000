import type { CSSProperties, ReactNode } from "react";
import {
  Bot,
  Check,
  ChevronRight,
  CircleAlert,
  Clock,
  Folder,
  GitBranch,
  GitCommitHorizontal,
  GitPullRequest,
  Globe,
  Info,
  LoaderCircle,
  MessageCircleQuestion,
  MessageSquare,
  ShieldAlert,
  SquareTerminal,
  X,
  type LucideIcon,
} from "lucide-react";
import { openLink } from "../../lib/browser";
import type { Part, Segment } from "../../lib/luaUi";

/** The icons a segment can name; any other icon is a Nerd Font glyph. */
const icons: Record<string, LucideIcon> = {
  "chevron-right": ChevronRight,
  folder: Folder,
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

/** One part: its icon, then its text and nested parts, in its colours and look. */
function PartView({ part, size, select }: { part: Part; size: number; select: (id: string) => void }) {
  const fg = color(part.fg);
  const bg = color(part.bg);
  const icon = part.icon ? <Icon name={part.icon} size={part.small ? size - 1 : size} fg={fg} /> : null;
  const content: ReactNode = (
    <>
      {part.text}
      {part.parts.map((child, index) => (
        <PartView key={index} part={child} size={size} select={select} />
      ))}
    </>
  );
  // A bare icon sits in the row like the built-in ones do.
  if (icon && !part.text && !part.parts.length && !part.style && !bg && !part.title) return icon;
  const style: CSSProperties = { color: fg, background: bg };
  if (part.style === "badge" && fg) style.borderColor = `color-mix(in srgb, ${fg} 45%, transparent)`;
  if (part.bold) style.fontWeight = 600;
  const className = [
    "seg-part",
    part.style && `seg-${part.style}`,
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
      <kbd className={`status-bar-chord ${className}`} style={style} title={part.title ?? undefined} aria-live="polite">
        {icon}
        {content}
      </kbd>
    );
  }
  if (part.link) {
    const url = part.link;
    return (
      <a
        href={url}
        className={className}
        style={style}
        title={part.title ?? undefined}
        onClick={(event) => {
          event.preventDefault();
          openLink(url, event);
        }}
      >
        {icon}
        {content}
      </a>
    );
  }
  if (part.thread) {
    const id = part.thread;
    return (
      <button type="button" className={`seg-button ${className}`} style={style} title={part.title ?? undefined} onClick={() => select(id)}>
        {icon}
        {content}
      </button>
    );
  }
  return (
    <span
      className={className}
      style={style}
      title={part.title ?? undefined}
      role={part.style === "mode" ? "status" : undefined}
    >
      {icon}
      {content}
    </span>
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
          <span key={index} className="status-bar-segment" title={segment.title ?? undefined}>
            {segment.parts.map((part, at) => (
              <PartView key={at} part={part} size={12} select={select} />
            ))}
          </span>
        ),
      )}
    </>
  );
}

function Row({ row, select }: { row: Segment; select: (id: string) => void }) {
  if (row.error) {
    return (
      <div className="thread-info-row seg-error" title={row.error}>
        {row.error}
      </div>
    );
  }
  const parts = row.parts.map((part, index) => <PartView key={index} part={part} size={13} select={select} />);
  if (row.style === "heading") return <div className="thread-info-heading">{parts}</div>;
  const className = [
    "thread-info-row",
    row.style === "code" && "seg-row-code",
    row.indent && "seg-row-indent",
    row.separator && "seg-row-separator",
  ]
    .filter(Boolean)
    .join(" ");
  if (row.thread || row.link) {
    const thread = row.thread;
    const link = row.link;
    return (
      <button
        type="button"
        className={`thread-info-sub ${row.separator ? "seg-row-separator" : ""}`}
        title={row.title ?? undefined}
        onClick={(event) => (thread ? select(thread) : openLink(link!, event))}
      >
        {parts}
      </button>
    );
  }
  return (
    <div className={className} title={row.title ?? undefined}>
      {parts}
    </div>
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
