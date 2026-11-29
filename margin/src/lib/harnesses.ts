import { useEffect, useState } from "react";
import { api } from "./api";
import type { HarnessInfo } from "./types";

// The backend owns the harness list; the UI treats ids as opaque and never
// names a specific agent CLI. Loaded once per session and shared.
let cached: HarnessInfo[] | null = null;
let loading: Promise<HarnessInfo[]> | null = null;

export function loadHarnesses(): Promise<HarnessInfo[]> {
  if (cached) return Promise.resolve(cached);
  loading ??= api.listHarnesses().then(
    (result) => (cached = result),
    (failure) => {
      loading = null;
      throw failure;
    },
  );
  return loading;
}

/** Display name for a harness id, falling back to the id itself. */
export function harnessName(harnesses: HarnessInfo[], id: string | null | undefined): string {
  return harnesses.find((harness) => harness.id === id)?.name || id || "the agent";
}

export function useHarnesses(): { harnesses: HarnessInfo[]; error: string | null } {
  const [harnesses, setHarnesses] = useState<HarnessInfo[]>(cached ?? []);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    void loadHarnesses()
      .then((result) => {
        if (alive) setHarnesses(result);
      })
      .catch((failure) => {
        if (alive) setError(failure instanceof Error ? failure.message : String(failure));
      });
    return () => {
      alive = false;
    };
  }, []);
  return { harnesses, error };
}

export function useHarnessName(id: string | null | undefined): string {
  return harnessName(useHarnesses().harnesses, id);
}
