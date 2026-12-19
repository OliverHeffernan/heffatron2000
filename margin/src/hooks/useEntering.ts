import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { motionMs, reducedMotion } from "../lib/motion";

/** IDs that have just appeared in `ids`, for an entrance animation. Nothing counts as new
 *  until `ready`, so what is there on load does not animate. Each stays new for `ms`,
 *  times the motion scale. */
export function useEntering(ids: string[], ready = true, ms = 600) {
  const known = useRef<Set<string> | null>(null);
  const [entering, setEntering] = useState<ReadonlySet<string>>(new Set());
  const key = ids.join("\n");
  useLayoutEffect(() => {
    if (!ready) return;
    const fresh = known.current ? ids.filter((id) => !known.current!.has(id)) : [];
    known.current = new Set(ids);
    if (fresh.length && !reducedMotion()) {
      setEntering((current) => new Set([...current, ...fresh]));
    }
  }, [key, ready]);
  useEffect(() => {
    if (!entering.size) return;
    const timeout = window.setTimeout(() => setEntering(new Set()), motionMs(ms));
    return () => window.clearTimeout(timeout);
  }, [entering, ms]);
  return entering;
}
