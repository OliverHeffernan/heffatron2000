import { useSyncExternalStore } from "react";

/** Narrower than this, such as any iPhone or an iPad in Slide Over, a workspace shows one
 *  pane at a time and the workspace list slides over it. Desktop windows never get this
 *  narrow. */
const query = "(max-width: 700px)";

function subscribe(changed: () => void) {
  const list = window.matchMedia(query);
  list.addEventListener("change", changed);
  return () => list.removeEventListener("change", changed);
}

/** Whether the window is narrow enough for one pane at a time. */
export function useCompact() {
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches);
}
