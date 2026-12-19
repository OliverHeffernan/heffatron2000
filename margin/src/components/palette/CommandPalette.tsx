import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { flushSync } from "react-dom";
import { ChevronRight, Command, CornerDownLeft, LoaderCircle } from "lucide-react";
import { errorText } from "../../lib/format";
import { fuzzyMatch } from "../../lib/fuzzy";
import { motionMs } from "../../lib/motion";
import { formatKeys, keysFor, matchesAction } from "../../lib/shortcuts";
import { useConfig } from "../ConfigProvider";
import { toast } from "../app/Toasts";
import { PathPicker } from "./PathPicker";
import { markUsed, recentItems } from "./recent";
import type { PaletteItem, PaletteLevel } from "./types";
import "./CommandPalette.css";

/** One level of the palette: what it shows, and where the user is in it. */
interface Frame {
  key: number;
  level: PaletteLevel;
  /** Recently used items are remembered by their path through the levels. */
  path: string;
  items: PaletteItem[] | null;
  loading: boolean;
  error: string | null;
  query: string;
  active: number;
}

interface Row {
  item: PaletteItem;
  indices: number[];
  recent: boolean;
}

const closeMs = 140;
let frames = 0;

function frameFor(level: PaletteLevel, path: string): Frame {
  const items = level.kind === "list" && Array.isArray(level.items) ? level.items : null;
  return {
    key: ++frames,
    level,
    path,
    items,
    loading: level.kind === "list" && !items,
    error: null,
    query: level.kind === "input" ? (level.initial ?? "") : "",
    active: 0,
  };
}

/** Recently used items first when nothing is typed; otherwise the best fuzzy matches,
 *  with a nudge for recent use. */
function rank(items: PaletteItem[], query: string, path: string): Row[] {
  const recent = recentItems();
  const order = new Map<string, number>();
  recent.forEach((item, index) => {
    if (item.startsWith(`${path}/`)) order.set(item.slice(path.length + 1), index);
  });
  if (!query.trim()) {
    const recents = items
      .filter((item) => order.has(item.id) && (item.run || item.open))
      .sort((a, b) => order.get(a.id)! - order.get(b.id)!)
      .slice(0, 5);
    const first = new Set(recents);
    return [
      ...recents.map((item) => ({ item, indices: [], recent: true })),
      ...items.filter((item) => !first.has(item)).map((item) => ({ item, indices: [], recent: false })),
    ];
  }
  const rows: (Row & { score: number })[] = [];
  for (const item of items) {
    const title = fuzzyMatch(query, item.title);
    const extra = title
      ? null
      : fuzzyMatch(query, `${item.group ?? ""} ${item.title} ${item.keywords ?? ""} ${item.description ?? ""}`);
    const match = title ?? (extra && { score: extra.score - 25, indices: [] });
    if (!match) continue;
    const used = order.get(item.id);
    const bonus = used === undefined ? 0 : Math.max(4, 20 - used);
    rows.push({ item, indices: match.indices, recent: used !== undefined, score: match.score + bonus });
  }
  return rows.sort((a, b) => b.score - a.score);
}

interface CommandPaletteProps {
  open: boolean;
  /** The top level, made each time the palette opens. */
  root: () => PaletteLevel;
  onClose: () => void;
}

/** A searchable list of commands over the window, opened with `command_palette`. Items
 *  can open nested lists, text fields or a path picker in the same box. */
export function CommandPalette({ open, root, onClose }: CommandPaletteProps) {
  const { keymap } = useConfig();
  const [stack, setStack] = useState<Frame[]>([]);
  const [mounted, setMounted] = useState(false);
  const previousFocus = useRef<HTMLElement | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const frame = stack.at(-1);

  useLayoutEffect(() => {
    if (open) {
      previousFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      setStack([frameFor(root(), "")]);
      setMounted(true);
      return;
    }
    const timer = window.setTimeout(() => setMounted(false), motionMs(closeMs));
    return () => window.clearTimeout(timer);
  }, [open]);

  // Load a level's items when it opens, and any that arrive later.
  const frameKey = frame?.key;
  useEffect(() => {
    if (!frame || frame.level.kind !== "list") return;
    const { level, key } = frame;
    const patch = (change: (current: Frame) => Partial<Frame>) =>
      setStack((current) => current.map((item) => (item.key === key ? { ...item, ...change(item) } : item)));
    if (typeof level.items === "function") {
      level.items().then(
        (items) => patch((current) => ({ items: [...items, ...(current.items ?? [])], loading: false })),
        (failure) => patch(() => ({ error: errorText(failure), loading: false, items: [] })),
      );
    }
    level.more?.().then(
      (more) => more.length && patch((current) => ({ items: [...(current.items ?? []), ...more] })),
      (failure) => patch(() => ({ error: errorText(failure) })),
    );
  }, [frameKey]);

  useEffect(() => {
    if (open && frame?.level.kind !== "path") input.current?.focus();
  }, [open, frameKey]);

  const rows = useMemo(
    () => (frame?.items ? rank(frame.items, frame.query, frame.path) : []),
    [frame?.items, frame?.query, frame?.path],
  );
  const active = Math.min(frame?.active ?? 0, Math.max(0, rows.length - 1));
  useEffect(() => {
    list.current?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active, frameKey]);

  const setFrame = (change: Partial<Frame>) =>
    setStack((current) => current.map((item, index) => (index === current.length - 1 ? { ...item, ...change } : item)));

  function close() {
    flushSync(onClose);
    previousFocus.current?.focus({ preventScroll: true });
  }
  /** Closes, puts focus back where it was, then does `action`, so its changes land there. */
  function finish(action: () => void | Promise<void>) {
    close();
    try {
      void Promise.resolve(action()).catch((failure) => toast(errorText(failure), "error"));
    } catch (failure) {
      toast(errorText(failure), "error");
    }
  }
  function back(to = stack.length - 2) {
    if (to < 0) return;
    setStack((current) => current.slice(0, to + 1));
  }

  async function choose(item: PaletteItem) {
    if (!frame) return;
    if (item.open || item.run) markUsed(`${frame.path}/${item.id}`);
    if (item.run) return finish(item.run);
    if (!item.open) return;
    try {
      const level = await item.open();
      setStack((current) => [...current, frameFor(level, `${frame.path}/${item.id}`)]);
    } catch (failure) {
      setFrame({ error: errorText(failure) });
    }
  }

  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (!frame || event.nativeEvent.isComposing) return;
    const down = event.key === "ArrowDown" || matchesAction(event.nativeEvent, keymap, "l", "list_down");
    const up = event.key === "ArrowUp" || matchesAction(event.nativeEvent, keymap, "l", "list_up");
    if (frame.level.kind === "list" && (down || up)) {
      event.preventDefault();
      if (rows.length) setFrame({ active: (active + (down ? 1 : -1) + rows.length) % rows.length });
    } else if (frame.level.kind === "list" && (event.key === "PageDown" || event.key === "PageUp")) {
      event.preventDefault();
      const step = event.key === "PageDown" ? 8 : -8;
      setFrame({ active: Math.max(0, Math.min(rows.length - 1, active + step)) });
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (frame.level.kind === "input") {
        const level = frame.level;
        const text = frame.query.trim();
        if (text) finish(() => level.submit(text));
      } else if (rows[active]) {
        void choose(rows[active].item);
      }
    } else if (event.key === "Tab") {
      event.preventDefault();
    } else if (event.key === "Backspace" && !frame.query && stack.length > 1) {
      event.preventDefault();
      back();
    }
  }

  if (!mounted || !frame) return null;
  const closing = !open;
  const { level } = frame;
  const shortcutHint = (
    <footer className="palette-footer">
      {level.kind === "list" ? (
        <>
          {(rows[active]?.item.open || rows[active]?.item.run) && (
            <span>
              <kbd>↵</kbd> {rows[active]?.item.open ? "Open" : "Run"}
            </span>
          )}
          <span>
            <kbd>{formatKeys(keysFor(keymap, "list_down", "l"))}</kbd>
            <kbd>{formatKeys(keysFor(keymap, "list_up", "l"))}</kbd> Move
          </span>
        </>
      ) : (
        <span>
          <kbd>↵</kbd> Done
        </span>
      )}
      {stack.length > 1 && (
        <span>
          <kbd>⌫</kbd> Back
        </span>
      )}
      <span>
        <kbd>Esc</kbd> Close
      </span>
    </footer>
  );

  return (
    <div
      className={`palette-backdrop${closing ? " palette-closing" : ""}`}
      onMouseDown={(event) => event.target === event.currentTarget && close()}
    >
      <div
        className="palette"
        role="dialog"
        aria-modal={closing ? undefined : "true"}
        aria-label="Command palette"
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            close();
          }
        }}
      >
        <nav className="palette-crumbs" aria-label="Palette levels">
          <button type="button" className="palette-crumb" onClick={() => back(0)} disabled={stack.length === 1}>
            <Command size={12} aria-hidden="true" /> Commands
          </button>
          {stack.slice(1).map((item, index) => (
            <Fragment key={item.key}>
              <ChevronRight size={12} aria-hidden="true" className="palette-crumb-separator" />
              <button
                type="button"
                className="palette-crumb"
                disabled={index + 1 === stack.length - 1}
                onClick={() => back(index + 1)}
              >
                {item.level.title}
              </button>
            </Fragment>
          ))}
        </nav>
        <div className="palette-level" key={frame.key}>
          {level.kind === "path" ? (
            <PathPicker
              base={level.base}
              device={level.device}
              mode={level.mode}
              initial={level.initial}
              placeholder={level.placeholder}
              placements={level.placements}
              onSubmit={(path, placement) => finish(() => level.submit(path, placement))}
              onBack={stack.length > 1 ? () => back() : undefined}
            />
          ) : (
            <>
              <div className="palette-search">
                {level.kind === "list" ? (
                  <Command size={15} aria-hidden="true" className="palette-search-icon" />
                ) : (
                  <CornerDownLeft size={15} aria-hidden="true" className="palette-search-icon" />
                )}
                <input
                  ref={input}
                  className="palette-input"
                  value={frame.query}
                  placeholder={level.placeholder ?? (level.kind === "list" ? "Type a command" : "")}
                  spellCheck={false}
                  autoCapitalize="off"
                  autoCorrect="off"
                  aria-label={level.title}
                  role={level.kind === "list" ? "combobox" : undefined}
                  aria-expanded={level.kind === "list" ? true : undefined}
                  aria-controls={level.kind === "list" ? "palette-options" : undefined}
                  aria-activedescendant={level.kind === "list" && rows[active] ? `palette-row-${active}` : undefined}
                  onChange={(event) => setFrame({ query: event.target.value, active: 0, error: null })}
                  onKeyDown={keyDown}
                  onFocus={(event) => level.kind === "input" && event.target.select()}
                />
                {frame.loading && <LoaderCircle size={14} className="spin palette-spinner" aria-hidden="true" />}
              </div>
              {frame.error && <p className="palette-problem palette-message">{frame.error}</p>}
              {level.kind === "input" ? (
                level.hint && <p className="palette-hint palette-message">{level.hint}</p>
              ) : (
                <div className="palette-list" id="palette-options" role="listbox" ref={list}>
                  {rows.map((row, index) => (
                    <PaletteRow
                      key={row.item.id}
                      row={row}
                      index={index}
                      active={index === active}
                      hover={() => index !== active && setFrame({ active: index })}
                      choose={() => void choose(row.item)}
                    />
                  ))}
                  {!frame.loading && !rows.length && (
                    <p className="palette-empty">
                      {frame.query ? "No matching commands" : (level.empty ?? "Nothing here")}
                    </p>
                  )}
                </div>
              )}
            </>
          )}
        </div>
        {level.kind !== "path" && shortcutHint}
      </div>
    </div>
  );
}

function PaletteRow(props: { row: Row; index: number; active: boolean; hover: () => void; choose: () => void }) {
  const { row, index, active } = props;
  const { item } = row;
  return (
    <div
      id={`palette-row-${index}`}
      role="option"
      aria-selected={active}
      data-index={index}
      data-active={active || undefined}
      data-inert={!item.run && !item.open ? true : undefined}
      className="palette-row"
      onMouseMove={props.hover}
      onMouseDown={(event) => event.preventDefault()}
      onClick={props.choose}
    >
      {item.icon && <span className="palette-row-icon">{item.icon}</span>}
      <span className="palette-row-text">
        <span className="palette-row-title">
          <Marked text={item.title} indices={row.indices} />
        </span>
        {item.description && <span className="palette-row-description">{item.description}</span>}
      </span>
      {row.recent && <span className="palette-badge">Recent</span>}
      {item.group && !row.recent && <span className="palette-row-group">{item.group}</span>}
      {item.shortcut && <kbd className="palette-shortcut">{formatKeys(item.shortcut)}</kbd>}
      {item.open && <ChevronRight size={14} aria-hidden="true" className="palette-row-more" />}
    </div>
  );
}

function Marked({ text, indices }: { text: string; indices: number[] }) {
  if (!indices.length) return <>{text}</>;
  const marked = new Set(indices);
  const parts: { text: string; mark: boolean }[] = [];
  for (let index = 0; index < text.length; index++) {
    const mark = marked.has(index);
    const last = parts.at(-1);
    if (last && last.mark === mark) last.text += text[index];
    else parts.push({ text: text[index], mark });
  }
  return (
    <>
      {parts.map((part, index) => (part.mark ? <mark key={index}>{part.text}</mark> : <Fragment key={index}>{part.text}</Fragment>))}
    </>
  );
}
