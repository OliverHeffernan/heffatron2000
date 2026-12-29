import { useState, type RefObject } from "react";
import { inputTerminal } from "../../lib/keymap";
import "./TerminalKeys.css";

/** Keys a phone's keyboard lacks, sent as a terminal reads them. */
const keys: [label: string, data: string, name?: string][] = [
  ["Esc", "\x1b", "Escape"],
  ["Tab", "\t"],
  ["↑", "\x1b[A", "Up"],
  ["↓", "\x1b[B", "Down"],
  ["←", "\x1b[D", "Left"],
  ["→", "\x1b[C", "Right"],
  ["|", "|"],
  ["~", "~"],
  ["/", "/"],
  ["-", "-"],
];

/** `data` typed with Ctrl held: a letter or one of @[\]^_ becomes its control character. */
export function withControl(data: string) {
  if (data.length !== 1) return data;
  const code = data.toUpperCase().charCodeAt(0);
  if (data === " ") return "\0";
  return code >= 64 && code <= 95 ? String.fromCharCode(code & 0x1f) : data;
}

interface TerminalKeysProps {
  /** The element the terminal is drawn in. */
  host: RefObject<HTMLDivElement | null>;
  /** Whether Ctrl is held for the next key. */
  control: boolean;
  setControl: (held: boolean) => void;
}

/** A row of keys above the on-screen keyboard: Esc, Tab, Ctrl, the arrows and symbols that
 *  are hard to reach. Ctrl holds for the next key, typed here or on the keyboard. */
export function TerminalKeys({ host, control, setControl }: TerminalKeysProps) {
  const [pressed, setPressed] = useState<string | null>(null);
  const send = (data: string) => {
    if (host.current) inputTerminal(host.current, data);
  };
  // Pointer-down, with its default prevented, keeps the keyboard and focus in the terminal.
  const press = (id: string, action: () => void) => ({
    onPointerDown: (event: React.PointerEvent) => {
      event.preventDefault();
      setPressed(id);
      action();
    },
    onPointerUp: () => setPressed(null),
    onPointerLeave: () => setPressed(null),
  });
  return (
    <div className="terminal-keys" role="toolbar" aria-label="Terminal keys">
      <button
        type="button"
        aria-pressed={control}
        tabIndex={-1}
        {...press("ctrl", () => setControl(!control))}
      >
        Ctrl
      </button>
      {keys.map(([label, data, name]) => (
        <button
          key={label}
          type="button"
          aria-label={name}
          tabIndex={-1}
          data-pressed={pressed === label || undefined}
          {...press(label, () => send(data))}
        >
          {label}
        </button>
      ))}
    </div>
  );
}
