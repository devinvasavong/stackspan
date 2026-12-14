"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { api, type ApiResult, type Session } from "./api";

export type Loaded<T> =
  | { kind: "loading" }
  | { kind: "disconnected" }
  | { kind: "error"; message: string; status: number }
  | { kind: "ready"; session: Session; data: T };

/**
 * Loads the connected repository, then `load(session)` for it. `reload`
 * starts over; an older load that finishes late is dropped.
 */
export function useRepository<T>(load: (session: Session) => Promise<ApiResult<T>>) {
  const [state, setState] = useState<Loaded<T>>({ kind: "loading" });
  const run = useRef(0);
  const loader = useRef(load);
  loader.current = load;

  const reload = useCallback(async () => {
    const id = ++run.current;
    setState({ kind: "loading" });
    const session = await api.session();
    if (id !== run.current) return;
    if (!session.ok) {
      setState(session.status === 401 ? { kind: "disconnected" } : { kind: "error", message: session.data.message, status: session.status });
      return;
    }
    const result = await loader.current(session.data);
    if (id !== run.current) return;
    setState(
      result.ok
        ? { kind: "ready", session: session.data, data: result.data }
        : { kind: "error", message: result.data.message, status: result.status },
    );
  }, []);

  useEffect(() => {
    reload();
  }, [reload]);

  return [state, reload] as const;
}
