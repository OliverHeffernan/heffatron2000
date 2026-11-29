import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/api";
import { errorText } from "../lib/format";
import type { AppState, Task } from "../lib/types";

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
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    // Events that arrive before the first load win over the loaded copy.
    const incoming = new Map<string, Task>();
    let initialized = false;
    setError(null);
    setLoaded(false);
    void (async () => {
      try {
        unlisten = await api.subscribe((task) => {
          if (!alive) return;
          if (initialized) update(task);
          else incoming.set(task.id, task);
        });
        if (!alive) {
          unlisten();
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
        if (alive) {
          setError(errorText(failure));
          setLoaded(true);
        }
      }
    })();
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [update, attempt]);
  const reconnect = () => setAttempt((value) => value + 1);
  return { state, setState, update, loaded, error, setError, reconnect };
}
