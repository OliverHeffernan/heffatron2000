import { useEffect, useMemo, useRef, useState, type SetStateAction } from "react";
import { setPreference, usePreference, type Preference } from "../lib/preferences";

const pause = 300;

/** A thread's message draft. The daemon keeps it, so it survives closing the window and
 *  shows on every device; it is saved once typing pauses, and an empty one is forgotten. */
export function useDraft(taskId: string) {
  const preference = useMemo<Preference<string>>(
    () => ({ key: `draft.${taskId}`, shared: true, fallback: "" }),
    [taskId],
  );
  const [kept] = usePreference(preference);
  const [draft, setLocal] = useState(kept);
  const current = useRef(draft);
  /** Values this window saved, so their echo does not undo newer typing. */
  const saved = useRef<string[]>([]);
  const timer = useRef<number | undefined>(undefined);
  const flush = useRef(() => {});
  flush.current = () => {
    if (timer.current === undefined) return;
    window.clearTimeout(timer.current);
    timer.current = undefined;
    saved.current = [...saved.current.slice(-9), current.current];
    setPreference(preference, current.current || undefined);
  };

  // Another thread, or the window closing: keep what was typed.
  useEffect(() => {
    current.current = kept;
    setLocal(kept);
    saved.current = [];
    return () => flush.current();
  }, [preference]);
  // Another device's edit.
  useEffect(() => {
    if (timer.current === undefined && !saved.current.includes(kept) && kept !== current.current) {
      current.current = kept;
      setLocal(kept);
    }
  }, [kept]);

  function setDraft(action: SetStateAction<string>) {
    const next = typeof action === "function" ? action(current.current) : action;
    if (next === current.current) return;
    current.current = next;
    setLocal(next);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => flush.current(), next ? pause : 0);
  }
  return [draft, setDraft] as const;
}
