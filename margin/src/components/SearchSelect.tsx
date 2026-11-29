import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { KeyboardEvent, ReactNode } from "react";
import { ChevronDown, Check } from "lucide-react";
import "./SearchSelect.css";

export type SearchSelectOption = { value: string; label: string; description?: string };
export type SearchSelectProps = {
  label: string;
  value: string;
  options: SearchSelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  placeholder?: string;
  /** Compact footer trigger: icon and value only, label kept for assistive tech. */
  icon?: ReactNode;
  /** Muted text shown after the value inside the trigger. */
  detail?: string;
  /** Extra controls below the options, inside the popup. */
  footer?: ReactNode;
};

export function SearchSelect({ label, value, options, onChange, disabled = false, placeholder = "Select an option…", icon, detail, footer }: SearchSelectProps) {
  const id = useId();
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [activeValue, setActiveValue] = useState(value);
  const expanded = open && !disabled;
  const selected = options.find(option => option.value === value);
  const needle = query.trim().toLocaleLowerCase();
  const filtered = options.filter(option => `${option.label}\n${option.value}\n${option.description ?? ""}`.toLocaleLowerCase().includes(needle));
  const activeIndex = Math.max(0, filtered.findIndex(option => option.value === activeValue));

  function show(last = false) {
    setQuery("");
    setActiveValue(last ? options.at(-1)?.value ?? "" : value);
    setOpen(true);
  }

  function close(restoreFocus = false) {
    setOpen(false);
    if (restoreFocus) trigger.current?.focus();
  }

  function choose(option: SearchSelectOption) {
    onChange(option.value);
    close(true);
  }

  function navigate(event: KeyboardEvent<HTMLInputElement>) {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const direction = event.key === "ArrowDown" ? 1 : -1;
      const index = (activeIndex + direction + filtered.length) % filtered.length;
      setActiveValue(filtered[index]?.value ?? "");
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (filtered[activeIndex]) choose(filtered[activeIndex]);
    }
  }

  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);

  useLayoutEffect(() => {
    if (!expanded || !popup.current || !trigger.current) return;
    const panel = popup.current;
    // The native top layer escapes overflow/containment in tiled panes and
    // remains above a modal dialog without moving outside its focus scope.
    panel.showPopover?.();
    const position = () => {
      const anchor = trigger.current?.getBoundingClientRect();
      if (!anchor) return;
      const margin = 8;
      const gap = 4;
      const width = Math.min(Math.max(anchor.width, 280), window.innerWidth - margin * 2);
      const below = Math.max(0, window.innerHeight - anchor.bottom - gap - margin);
      const above = Math.max(0, anchor.top - gap - margin);
      const upwards = below < 240 && above > below;
      panel.style.width = `${Math.max(0, width)}px`;
      panel.style.maxHeight = `${upwards ? above : below}px`;
      panel.style.left = `${Math.max(margin, Math.min(anchor.left, window.innerWidth - width - margin))}px`;
      panel.style.top = `${Math.max(margin, upwards ? anchor.top - gap - Math.min(panel.scrollHeight, above) : anchor.bottom + gap)}px`;
    };
    position();
    input.current?.focus();
    window.addEventListener("resize", position);
    window.addEventListener("scroll", position, true);
    const observer = new ResizeObserver(position);
    observer.observe(trigger.current);
    observer.observe(panel);
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => {
      panel.hidePopover?.();
      observer.disconnect();
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", position, true);
      document.removeEventListener("pointerdown", outside, true);
    };
  }, [expanded]);

  useEffect(() => {
    if (expanded) list.current?.children[activeIndex]?.scrollIntoView({ block: "nearest" });
  }, [expanded, activeIndex, query]);

  return <div className={icon ? "search-select compact" : "search-select"} ref={root} onBlur={event => {
    // Let Tab follow DOM order (including Shift+Tab back to the trigger),
    // then dismiss. Options themselves never add extra tab stops.
    if (!event.currentTarget.contains(event.relatedTarget) || event.relatedTarget === trigger.current) setOpen(false);
  }} onKeyDown={event => {
    if (expanded && event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    }
  }}>
    <span className={icon ? "search-select-label sr-only" : "search-select-label"} id={`${id}-label`}>{label}</span>
    <button className="search-select-trigger" ref={trigger} type="button" aria-labelledby={`${id}-label ${id}-value`} aria-haspopup="listbox" aria-expanded={expanded} aria-controls={expanded ? `${id}-list` : undefined} disabled={disabled} onPointerDown={event => {
      if (expanded) event.preventDefault();
    }} onClick={() => expanded ? close(true) : show()} onKeyDown={event => {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        show(event.key === "ArrowUp");
      }
    }}>
      {icon}
      <span id={`${id}-value`} title={selected?.label ?? value}>{selected?.label ?? (value ? `Unavailable · ${value}` : placeholder)}</span>
      {detail && <span className="search-select-detail">{detail}</span>}
      <ChevronDown size={12} aria-hidden="true" />
    </button>
    {expanded && <div className="search-select-popup" ref={popup} popover="manual">
      <input ref={input} className="search-select-input" role="combobox" aria-label={`Search ${label}`} aria-autocomplete="list" aria-expanded="true" aria-controls={`${id}-list`} aria-activedescendant={filtered.length ? `${id}-option-${activeIndex}` : undefined} placeholder={placeholder === "Select an option…" ? "Search…" : placeholder} autoComplete="off" spellCheck={false} value={query} onChange={event => {
        setQuery(event.target.value);
        setActiveValue("");
      }} onKeyDown={navigate} />
      <div className="search-select-options" ref={list} id={`${id}-list`} role="listbox" aria-labelledby={`${id}-label`}>
        {filtered.map((option, index) => <div className="search-select-option" id={`${id}-option-${index}`} key={option.value} role="option" aria-selected={option.value === value} data-active={index === activeIndex || undefined} onPointerMove={() => setActiveValue(option.value)} onPointerDown={event => event.preventDefault()} onClick={() => choose(option)}>
          <span className="search-select-option-text"><span>{option.label}</span>{option.description && <span className="search-select-description">{option.description}</span>}</span>
          {option.value === value && <Check size={13} aria-hidden="true" />}
        </div>)}
      </div>
      {!filtered.length && <div className="search-select-empty" role="status">No matching options</div>}
      {/* WebKit (macOS) does not focus a clicked button, so the search box would blur and
          close the popup before the click lands. Cancelling mousedown keeps focus in place. */}
      {footer && <div className="search-select-footer" onMouseDown={event => event.preventDefault()}>{footer}</div>}
    </div>}
  </div>;
}
