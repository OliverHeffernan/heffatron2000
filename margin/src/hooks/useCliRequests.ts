import { useEffect, useRef } from "react";
import { followCliRequests } from "../lib/api";
import type { CliRequest } from "../lib/types";

/** Handles window requests from the `ht2` command once the app has loaded. */
export function useCliRequests(loaded: boolean, handle: (request: CliRequest) => void) {
  const latest = useRef(handle);
  latest.current = handle;
  useEffect(() => {
    if (!loaded) return;
    let unlisten: (() => void) | undefined;
    let alive = true;
    void followCliRequests((request) => latest.current(request)).then((stop) => {
      if (alive) unlisten = stop;
      else stop();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [loaded]);
}
