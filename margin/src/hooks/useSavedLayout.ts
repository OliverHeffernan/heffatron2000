import { useEffect, useState } from "react";
import { leaf, readLayout, type Layout } from "../lib/layout";

/** A thread's pane layout, saved on this device. A missing or corrupt layout starts with
 *  one Chat tab. */
export function useSavedLayout(taskId: string) {
  const key = `margin.layout.${taskId}`;
  const [layout, setLayout] = useState<Layout>(() => {
    try {
      const raw = localStorage.getItem(key);
      const saved = raw === null ? undefined : readLayout(JSON.parse(raw));
      if (saved !== undefined) return saved;
    } catch {
      /* Corrupt or unavailable storage starts a fresh layout. */
    }
    return leaf();
  });
  useEffect(() => {
    try {
      localStorage.setItem(key, JSON.stringify(layout));
    } catch {
      /* Session layout still works. */
    }
  }, [layout, key]);
  return [layout, setLayout] as const;
}
