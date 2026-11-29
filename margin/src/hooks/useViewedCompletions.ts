import { useEffect, useState } from "react";
import type { Task } from "../lib/types";

const storageKey = "margin.viewed-completions";

/** An identity for a thread's finished result, or null while it has none to view. */
function completion(task: Task) {
  const replied = (messages: Task["messages"]) =>
    messages.some((message) => message.role === "assistant");
  const result =
    task.snapshots.length > 0 ||
    replied(task.messages) ||
    task.conversations.some((conversation) => replied(conversation.messages));
  if (task.status !== "idle" || task.error || task.approvals.length || !result) return null;
  // Use saved result identities, not refresh times or evidence freshness.
  return JSON.stringify([
    task.messages.at(-1)?.id,
    task.snapshots.at(-1)?.id,
    task.conversations.map((conversation) => conversation.messages.at(-1)?.id),
  ]);
}

function readViewed(): Record<string, string> {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(storageKey) ?? "{}");
    if (!saved || typeof saved !== "object" || Array.isArray(saved)) return {};
    return Object.fromEntries(
      Object.entries(saved).filter(([, value]) => typeof value === "string"),
    );
  } catch {
    return {};
  }
}

/** Whether the window is visible and focused, so a result counts as seen. */
function useWindowFocused() {
  const [focused, setFocused] = useState(false);
  useEffect(() => {
    const refresh = () => setFocused(document.visibilityState === "visible" && document.hasFocus());
    refresh();
    window.addEventListener("focus", refresh);
    window.addEventListener("blur", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      window.removeEventListener("blur", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, []);
  return focused;
}

/** Which threads finished since the user last viewed them. Opening a thread in the focused
 *  app marks its result viewed; the marks persist on this device. */
export function useViewedCompletions(tasks: Task[], selected: string, viewing: boolean) {
  const [viewed, setViewed] = useState(readViewed);
  const focused = useWindowFocused();
  useEffect(() => {
    if (!viewing || !focused) return;
    const task = tasks.find((item) => item.id === selected);
    const result = task && completion(task);
    if (!result) return;
    setViewed((previous) =>
      previous[selected] === result ? previous : { ...previous, [selected]: result },
    );
  }, [tasks, selected, viewing, focused]);
  useEffect(() => {
    try {
      localStorage.setItem(storageKey, JSON.stringify(viewed));
    } catch {
      // Read state still works for this session when storage is unavailable.
    }
  }, [viewed]);
  return (task: Task) => {
    const result = completion(task);
    return result !== null && viewed[task.id] !== result;
  };
}
