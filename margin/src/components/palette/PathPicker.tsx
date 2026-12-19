import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { File, Folder, FolderOpen, LoaderCircle } from "lucide-react";
import { errorText } from "../../lib/format";
import { formatKeys, keysFor, matchesAction, type Keymap } from "../../lib/shortcuts";
import { useConfig } from "../ConfigProvider";
import { paletteApi, type PathCompletion, type PathEntry } from "../../lib/paletteApi";
import type { Placement } from "./types";

/** Which placement the keys choose: Enter, or one of the open_* shortcuts. */
function placementKeys(event: KeyboardEvent, keymap: Keymap): Placement["keys"] | null {
  const names = ["open_split_right", "open_split_down", "open_new_workspace"] as const;
  const named = names.find((name) => matchesAction(event.nativeEvent, keymap, "l", name));
  if (named) return named;
  const plain = !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey;
  return event.key === "Enter" && plain ? "enter" : null;
}

const join = (dir: string, name: string) => `${dir.replace(/[\\/]+$/, "")}/${name}`;

export interface PathPickerProps {
  /** Where relative paths start; the home folder when unset. */
  base?: string;
  /** The device whose folders are listed, by its key; this computer when unset. */
  device?: string;
  /** Folders only, or files too. */
  mode?: "dir" | "file";
  initial?: string;
  placeholder?: string;
  /** Ways to open the path, by key; the first is plain Enter. */
  placements?: Placement[];
  /** The chosen path, absolute and existing, and how to open it. */
  onSubmit: (path: string, placement: string) => void;
  /** Backspace in an empty field. */
  onBack?: () => void;
  autoFocus?: boolean;
}

/** A path field that lists the matching folders (and files) as you type: `~`, absolute
 *  and relative paths, list_down/list_up (Ctrl+J/K) or the arrows to move, Tab to complete, Enter to open. */
export function PathPicker({
  base,
  device,
  mode = "dir",
  initial = "",
  placeholder,
  placements = [{ id: "open", label: "Open", keys: "enter" }],
  onSubmit,
  onBack,
  autoFocus = true,
}: PathPickerProps) {
  const { keymap } = useConfig();
  const [value, setValue] = useState(initial);
  const [completion, setCompletion] = useState<PathCompletion | null>(null);
  const [active, setActive] = useState(0);
  /** Moved onto an entry on purpose, so Enter opens it rather than the typed path. */
  const [touched, setTouched] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const request = useRef(0);
  const files = mode === "file";

  const complete = (text: string) => paletteApi.completePath(text, base, files, device);
  useEffect(() => {
    const id = ++request.current;
    setProblem(null);
    // Typing fast should not list every folder on the way.
    const timer = window.setTimeout(() => {
      setLoading(true);
      void complete(value)
        .then((next) => {
          if (id !== request.current) return;
          setCompletion(next);
          setActive(0);
          setTouched(false);
        })
        .catch((failure) => id === request.current && setProblem(errorText(failure)))
        .finally(() => id === request.current && setLoading(false));
    }, 35);
    return () => window.clearTimeout(timer);
  }, [value, base, device, files]);
  useEffect(() => {
    if (autoFocus) input.current?.focus();
  }, []);
  useEffect(() => {
    list.current
      ?.querySelector<HTMLElement>(`[data-index="${active}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const entries = completion?.entries ?? [];
  const segment = completion && value.startsWith(completion.prefix) ? value.slice(completion.prefix.length) : "";

  function fill(entry: PathEntry, prefix: string) {
    const next = `${prefix}${entry.name}${entry.dir ? "/" : ""}`;
    setValue(next);
    input.current?.focus();
  }

  async function submit(keys: Placement["keys"]) {
    const placement = placements.find((item) => item.keys === keys);
    if (!placement) return;
    // What is listed may be for an older value while a request is in flight.
    const current = completion && !loading ? completion : await complete(value).catch(() => null);
    if (!current) return;
    const entry = current.entries[active];
    if (entry && (touched || !current.target)) {
      if (files && entry.dir) return fill(entry, current.prefix);
      if (!current.dir) return;
      return onSubmit(join(current.dir, entry.name), placement.id);
    }
    const target = current.target;
    if (!target) return setProblem(value.trim() ? `Nothing at ${value}` : "Type a path");
    if (files && target.dir) {
      if (!value.endsWith("/")) setValue(value ? `${value}/` : value);
      return setProblem("Choose a file");
    }
    onSubmit(target.path, placement.id);
  }

  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.nativeEvent.isComposing) return;
    const down = event.key === "ArrowDown" || matchesAction(event.nativeEvent, keymap, "l", "list_down");
    const up = event.key === "ArrowUp" || matchesAction(event.nativeEvent, keymap, "l", "list_up");
    if (down || up) {
      event.preventDefault();
      event.stopPropagation();
      if (!entries.length) return;
      setActive((index) => (index + (down ? 1 : -1) + entries.length) % entries.length);
      setTouched(true);
    } else if (event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      const entry = entries[active];
      if (entry && completion && !event.shiftKey) fill(entry, completion.prefix);
    } else if (placementKeys(event, keymap) || event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      const keys = placementKeys(event, keymap);
      if (keys) void submit(keys);
    } else if (event.key === "Backspace" && !value && onBack) {
      event.preventDefault();
      event.stopPropagation();
      onBack();
    }
  }

  return (
    <div className="path-picker">
      <div className="palette-search">
        <FolderOpen size={16} aria-hidden="true" className="palette-search-icon" />
        <input
          ref={input}
          className="palette-input"
          value={value}
          placeholder={placeholder ?? (files ? "Path to a file: ~/, /, or relative" : "Path to a folder: ~/, /, or relative")}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          aria-label={files ? "File path" : "Folder path"}
          aria-autocomplete="list"
          aria-controls="path-picker-entries"
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={keyDown}
        />
        {loading && <LoaderCircle size={14} className="spin palette-spinner" aria-hidden="true" />}
      </div>
      <div className="path-picker-where">
        {problem ?? completion?.error ? (
          <span className="palette-problem">{problem ?? completion?.error}</span>
        ) : (
          <>
            <span className="path-picker-dir" title={completion?.dir ?? undefined}>
              {completion?.dir ?? " "}
            </span>
            {completion?.target && !touched && (
              <span className="path-picker-target">
                {completion.target.dir ? "folder" : "file"} exists
              </span>
            )}
          </>
        )}
      </div>
      <div className="palette-list" id="path-picker-entries" role="listbox" ref={list}>
        {entries.map((entry, index) => (
          <div
            key={entry.name}
            role="option"
            data-index={index}
            aria-selected={index === active}
            className="palette-row"
            data-active={index === active || undefined}
            data-touched={(index === active && touched) || undefined}
            onMouseMove={() => index !== active && (setActive(index), setTouched(true))}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => completion && fill(entry, completion.prefix)}
          >
            <span className="palette-row-icon">
              {entry.dir ? <Folder size={15} aria-hidden="true" /> : <File size={15} aria-hidden="true" />}
            </span>
            <span className="palette-row-text">
              <span className="palette-row-title">
                <Highlight text={entry.name} segment={segment} />
                {entry.dir && <span className="path-picker-slash">/</span>}
              </span>
            </span>
          </div>
        ))}
        {completion && !entries.length && !completion.error && (
          <p className="palette-empty">{files ? "No matching files or folders" : "No matching folders"}</p>
        )}
      </div>
      <footer className="palette-footer">
        {placements.map((placement) => (
          <span key={placement.id}>
            <kbd>{formatKeys(placement.keys === "enter" ? ["<CR>"] : keysFor(keymap, placement.keys, "l"))}</kbd> {placement.label}
          </span>
        ))}
        <span>
          <kbd>⇥</kbd> Complete
        </span>
        <span>
          <kbd>⌃J</kbd>
          <kbd>⌃K</kbd> Move
        </span>
      </footer>
    </div>
  );
}

function Highlight({ text, segment }: { text: string; segment: string }) {
  const at = segment ? text.toLowerCase().indexOf(segment.toLowerCase()) : -1;
  if (at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <mark>{text.slice(at, at + segment.length)}</mark>
      {text.slice(at + segment.length)}
    </>
  );
}
