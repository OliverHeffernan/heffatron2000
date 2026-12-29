import { useCallback, useEffect, useState } from "react";
import { api, desktop, devicesApi } from "../lib/api";
import { errorText } from "../lib/format";
import type { AppState, StreamedText, Task } from "../lib/types";

const empty: AppState = { tasks: [], settings: { harness: "", executables: {}, model: null } };

/** Every thread and the agent settings, kept current by the backend's task events.
 *  `reconnect` loads everything again after a failure. */
export function useAppState() {
  const [state, setState] = useState<AppState>(empty);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const update = useCallback((task: Task) => {
    setState((previous) => {
      const known = previous.tasks.some((item) => item.id === task.id);
      const tasks = known
        ? previous.tasks.map((item) => (item.id === task.id ? task : item))
        : [task, ...previous.tasks];
      return { ...previous, tasks };
    });
  }, []);
  /** Appends streamed reply text, replacing only the threads and messages it changes. */
  const append = useCallback((pieces: StreamedText[]) => {
    setState((previous) => {
      const tasks = previous.tasks.map((task) => {
        const mine = pieces.filter((piece) => piece.taskId === task.id);
        if (!mine.length) return task;
        let messages = task.messages;
        for (const { messageId, text } of mine) {
          const known = messages.some((message) => message.id === messageId);
          messages = known
            ? messages.map((message) =>
                message.id === messageId ? { ...message, text: message.text + text } : message,
              )
            : [
                ...messages,
                { id: messageId, role: "assistant" as const, text, createdAt: new Date().toISOString() },
              ];
        }
        return { ...task, messages };
      });
      return { ...previous, tasks };
    });
  }, []);
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    let unlistenText: (() => void) | undefined;
    let stopRetry: (() => void) | undefined;
    // Events that arrive before the first load win over the loaded copy.
    const incoming = new Map<string, Task>();
    let initialized = false;
    // Agents stream a piece of text per token, so pieces are applied once a frame. A
    // thread's own update applies them first, keeping them in order with it.
    let pending: StreamedText[] = [];
    let frame = 0;
    const flush = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      if (!pending.length) return;
      const pieces = pending;
      pending = [];
      append(pieces);
    };
    setError(null);
    setLoaded(false);
    void (async () => {
      try {
        unlisten = await api.subscribe((task) => {
          if (!alive) return;
          if (!initialized) {
            incoming.set(task.id, task);
            return;
          }
          flush();
          update(task);
        });
        // Text streamed before the first load is in the thread's next saved copy.
        unlistenText = await api.subscribeText((text) => {
          if (!alive || !initialized) return;
          pending.push(text);
          frame ||= requestAnimationFrame(flush);
        });
        if (!alive) {
          unlisten();
          unlistenText();
          return;
        }
        const initial = await api.getState();
        if (!alive) return;
        const tasks = initial.tasks.map((task) => incoming.get(task.id) ?? task);
        incoming.forEach((task) => {
          if (!tasks.some((item) => item.id === task.id)) tasks.unshift(task);
        });
        setState({ ...initial, tasks });
        initialized = true;
        setLoaded(true);
      } catch (failure) {
        if (!alive) return;
        setError(errorText(failure));
        setLoaded(true);
        // Until a load succeeds, thread updates wait for it, so load again as soon as a
        // daemon connects, as a phone's often does only once Tailscale is up.
        if (desktop) {
          const stop = await devicesApi.follow(() => setAttempt((value) => value + 1));
          if (alive) stopRetry = stop;
          else stop();
        }
      }
    })();
    return () => {
      alive = false;
      stopRetry?.();
      cancelAnimationFrame(frame);
      unlisten?.();
      unlistenText?.();
    };
  }, [update, append, attempt]);
  const reconnect = () => setAttempt((value) => value + 1);
  return { state, setState, update, loaded, error, setError, reconnect };
}
