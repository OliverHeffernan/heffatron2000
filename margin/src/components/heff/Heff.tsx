import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { ArrowUp, Sparkles, Square, Zap } from "lucide-react";
import { api, desktop, heffApi } from "../../lib/api";
import { errorText } from "../../lib/format";
import {
  HEFF_ID,
  heffEvents,
  nextPhrase,
  readable,
  type HeffApplied,
} from "../../lib/heff";
import { dismiss, notify } from "../../lib/notifications";
import { matchesShortcut } from "../../lib/shortcuts";
import type { Approval, Message, Task } from "../../lib/types";
import { useConfig } from "../ConfigProvider";
import { RichText } from "../markdown/RichText";
import { HeffClearConfirm } from "./HeffClearConfirm";
import { cancelHeffExit, playHeffExit } from "./heffExit";
import "./Heff.css";

/** opening and open show the window; closing fades it quickly; exiting hands it to the
 *  particle exit. */
type Phase = "closed" | "open" | "closing" | "exiting";

const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
/** System notes worth showing in Heff's window: what went wrong, not what went right. */
const worthShowing = (text: string) =>
  /not (applied|delivered|started|sent|made)|^No |Unsupported|refused/.test(text);
const MAX_SHOWN = 40;

/** Heff, the user's meta-agent: a floating prompt over the app, opened with the `heff`
 *  shortcut from anywhere, terminals included. Its conversation persists and is never a
 *  tab or listed thread. Always mounted, so its approval requests and the clear
 *  confirmation work while its window is closed. */
export function Heff() {
  const { shortcuts } = useConfig();
  const [task, setTask] = useState<Task | null>(null);
  const [phase, setPhase] = useState<Phase>("closed");
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const stage = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const log = useRef<HTMLDivElement>(null);
  /** Where focus was before Heff opened, to give it back on close. */
  const returnFocus = useRef<Element | null>(null);
  /** What the current turn did to the window. */
  const turn = useRef<{ acted: boolean; panes: Set<string> }>({ acted: false, panes: new Set() });
  const phaseRef = useRef(phase);
  phaseRef.current = phase;
  const confirmingRef = useRef(confirming);
  confirmingRef.current = confirming;
  const shown = phase === "open" || phase === "closing" || phase === "exiting";

  // Heff's conversation: loaded once, then kept current by its own updates and stream.
  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    const stops: (() => void)[] = [];
    void heffApi.state().then((loaded) => alive && setTask(loaded), (failure) => alive && setError(errorText(failure)));
    void heffApi.follow((next) => alive && setTask(next)).then((stop) => (alive ? stops.push(stop) : stop()));
    void api
      .subscribeText((piece) => {
        if (!alive || piece.taskId !== HEFF_ID) return;
        setTask((current) => {
          if (!current) return current;
          const known = current.messages.some((m) => m.id === piece.messageId);
          const messages = known
            ? current.messages.map((m) => (m.id === piece.messageId ? { ...m, text: m.text + piece.text } : m))
            : [...current.messages, { id: piece.messageId, role: "assistant" as const, text: piece.text, createdAt: new Date().toISOString() }];
          return { ...current, messages };
        });
      })
      .then((stop) => (alive ? stops.push(stop) : stop()));
    return () => {
      alive = false;
      stops.forEach((stop) => stop());
    };
  }, []);

  function open() {
    if (phaseRef.current === "open") return;
    cancelHeffExit();
    returnFocus.current = document.activeElement;
    setError(null);
    setPhase("open");
  }
  /** The quick close, for Esc and the shortcut; the conversation stays. */
  function close() {
    if (phaseRef.current !== "open") return;
    setPhase("closing");
    window.setTimeout(() => finish(), reducedMotion() ? 120 : 170);
  }
  function finish() {
    setPhase("closed");
    const target = returnFocus.current;
    returnFocus.current = null;
    if (target instanceof HTMLElement && target.isConnected) target.focus({ preventScroll: true });
  }
  /** The quiet particle close after a turn that only acted. */
  function exit() {
    if (phaseRef.current !== "open") return;
    const rect = stage.current?.getBoundingClientRect();
    if (!rect || reducedMotion()) return close();
    setPhase("exiting");
    // The window dissolves while the particles take over from it.
    window.setTimeout(() => finish(), 220);
    void playHeffExit(rect, [...turn.current.panes], nextPhrase());
  }

  // The shortcut, before terminals and editors see it: the window's own capture phase
  // runs ahead of every element's handlers.
  const keys = useRef({ toggle: () => {}, escape: () => {} });
  keys.current = {
    toggle: () => (phaseRef.current === "open" ? close() : open()),
    escape: () => !confirming && close(),
  };
  useEffect(() => {
    const keydown = (event: globalThis.KeyboardEvent) => {
      if (event.isComposing) return;
      if (matchesShortcut(event, shortcuts.heff)) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) keys.current.toggle();
      } else if (event.key === "Escape" && phaseRef.current === "open" && !confirmingRef.current) {
        event.preventDefault();
        event.stopImmediatePropagation();
        keys.current.escape();
      }
    };
    window.addEventListener("keydown", keydown, true);
    return () => window.removeEventListener("keydown", keydown, true);
  }, [shortcuts.heff]);

  // Entry points for the rest of the app, such as command palette commands.
  useEffect(() => {
    const handlers: [string, (event: Event) => void][] = [
      [heffEvents.open, () => open()],
      [heffEvents.close, () => close()],
      [heffEvents.toggle, () => keys.current.toggle()],
      [heffEvents.clear, () => setConfirming(true)],
      [
        heffEvents.applied,
        (event) => {
          turn.current.acted = true;
          for (const pane of (event as CustomEvent<HeffApplied>).detail.panes) turn.current.panes.add(pane);
        },
      ],
    ];
    handlers.forEach(([name, handler]) => window.addEventListener(name, handler));
    return () => handlers.forEach(([name, handler]) => window.removeEventListener(name, handler));
  }, []);

  useLayoutEffect(() => {
    if (phase === "open") input.current?.focus({ preventScroll: true });
  }, [phase]);

  // A turn that ends having only acted closes the window with the exit animation.
  const status = task?.status;
  const previousStatus = useRef(status);
  useEffect(() => {
    const before = previousStatus.current;
    previousStatus.current = status;
    const wasWorking = before === "running" || before === "needsApproval";
    if (!task || !wasWorking || status !== "idle") return;
    const since = task.messages.length - 1 - [...task.messages].reverse().findIndex((m) => m.role === "user");
    const answers = task.messages.slice(since + 1).filter((m) => m.role === "assistant");
    const silent = answers.every((m) => !readable(m.text).text);
    const acted = turn.current.acted || answers.some((m) => readable(m.text).acted);
    if (silent && acted && !confirming) exit();
  }, [status]);

  // Approval requests become notifications, answerable with Heff's window closed.
  const posted = useRef(new Set<string>());
  const approvals = task?.approvals ?? [];
  useEffect(() => {
    const current = new Set(approvals.map((approval) => `heff-approval-${approval.id}`));
    for (const id of posted.current) if (!current.has(id)) dismiss(id);
    for (const approval of approvals) {
      const id = `heff-approval-${approval.id}`;
      if (posted.current.has(id)) continue;
      notify(approvalNotice(id, approval));
    }
    posted.current = current;
  }, [approvals.map((approval) => approval.id).join(" ")]);

  // Keep the newest message in view.
  const count = task?.messages.length ?? 0;
  const lastLength = task?.messages[count - 1]?.text.length ?? 0;
  useLayoutEffect(() => {
    const box = log.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [count, lastLength, phase, status]);

  // The prompt grows with its text, up to a share of the screen.
  useLayoutEffect(() => {
    const box = input.current;
    if (!box) return;
    box.style.height = "auto";
    const max = window.innerHeight * 0.3;
    box.style.height = `${Math.min(box.scrollHeight, max)}px`;
    box.style.overflowY = box.scrollHeight > max ? "auto" : "hidden";
  }, [draft, phase]);

  const working = status === "running" || status === "needsApproval";
  async function send() {
    const text = draft.trim();
    if (!text || sending) return;
    if (!desktop) {
      setError("Heff needs the desktop app.");
      return;
    }
    setSending(true);
    setError(null);
    turn.current = { acted: false, panes: new Set() };
    try {
      if (working) await api.steerMessage(HEFF_ID, text);
      else await heffApi.send(text);
      setDraft("");
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setSending(false);
    }
  }
  function keydown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      void send();
    }
  }
  async function clear() {
    setConfirming(false);
    try {
      setTask(await heffApi.clear());
      turn.current = { acted: false, panes: new Set() };
      notify({ id: "heff-cleared", title: "Heff's context was cleared", timeout: 2600 });
    } catch (failure) {
      notify({ id: "heff-cleared", title: "Heff's context was not cleared", body: errorText(failure), tone: "error", timeout: 6000 });
    }
  }

  const items = visible(task);
  return (
    <>
      {shown && (
        <div className={`heff-overlay ${phase}`} role="dialog" aria-modal="true" aria-label="Heff">
          <div className="heff-scrim" onMouseDown={() => close()} />
          <div className="heff-stage" ref={stage}>
            {(items.length > 0 || working || error) && (
              <div className="heff-log" ref={log} aria-live="polite">
                {items.map((item) => (
                  <HeffBubble key={item.id} message={item} />
                ))}
                {working && (
                  <div className="heff-bubble heff-thinking" aria-label="Heff is working">
                    <span />
                    <span />
                    <span />
                    {status === "needsApproval" && <em>waiting for your approval</em>}
                  </div>
                )}
                {(error || (status === "error" && task?.error)) && (
                  <div className="heff-bubble heff-error">{error ?? task?.error}</div>
                )}
              </div>
            )}
            <form
              className="heff-prompt"
              onSubmit={(event) => {
                event.preventDefault();
                void send();
              }}
            >
              <Sparkles className="heff-mark" size={18} aria-hidden="true" />
              <textarea
                ref={input}
                rows={1}
                value={draft}
                placeholder={working ? "Tell Heff more…" : "Ask Heff to do anything in heffatron2000…"}
                aria-label="Message Heff"
                onChange={(event) => setDraft(event.target.value)}
                onKeyDown={keydown}
              />
              {working && (
                <button
                  type="button"
                  className="icon heff-stop"
                  aria-label="Stop Heff"
                  title="Stop"
                  onClick={() => void api.interrupt(HEFF_ID).catch((failure) => setError(errorText(failure)))}
                >
                  <Square size={13} aria-hidden="true" />
                </button>
              )}
              <button
                type="submit"
                className="heff-send"
                aria-label="Send to Heff"
                disabled={!draft.trim() || sending}
              >
                <ArrowUp size={16} aria-hidden="true" />
              </button>
            </form>
          </div>
        </div>
      )}
      {confirming && <HeffClearConfirm cancel={() => setConfirming(false)} confirm={() => void clear()} />}
    </>
  );
}

/** What the window shows of the conversation: the user's messages, Heff's replies without
 *  their action blocks, messages from threads, and notes about what went wrong. */
function visible(task: Task | null): Message[] {
  if (!task) return [];
  const shown = task.messages.filter((message) => {
    if (message.role === "user" || message.role === "thread") return true;
    if (message.role === "assistant") return true;
    return message.role === "system" && worthShowing(message.text);
  });
  return shown.slice(-MAX_SHOWN);
}

function HeffBubble({ message }: { message: Message }) {
  if (message.role === "user") {
    return <div className="heff-bubble heff-user">{message.text}</div>;
  }
  if (message.role === "system") {
    return <div className="heff-bubble heff-note">{message.text}</div>;
  }
  if (message.role === "thread") {
    return (
      <div className="heff-bubble heff-thread">
        <span className="heff-from">From a thread</span>
        <RichText text={message.text} />
      </div>
    );
  }
  const { text, acted } = readable(message.text);
  if (!text && !acted) return null;
  return (
    <div className={`heff-bubble heff-reply${text ? "" : " heff-acted-only"}`}>
      {text && <RichText text={text} />}
      {acted && (
        <span className="heff-acted">
          <Zap size={11} aria-hidden="true" /> acted
        </span>
      )}
    </div>
  );
}

function approvalNotice(id: string, approval: Approval) {
  const what = approval.method.toLowerCase().includes("file")
    ? "edit files"
    : approval.command
      ? "run a command"
      : "use a tool";
  const answer = (decision: "accept" | "decline") => () => api.approve(HEFF_ID, approval.id, decision);
  return {
    id,
    title: `Heff wants to ${what}`,
    body: approval.reason || undefined,
    detail: [approval.command, approval.cwd && `in ${approval.cwd}`].filter(Boolean).join("\n") || approval.details,
    tone: "warning" as const,
    actions: [
      { label: "Deny", run: answer("decline") },
      { label: "Approve", primary: true, run: answer("accept") },
    ],
  };
}
