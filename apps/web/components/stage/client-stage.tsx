"use client";

import { useSyncExternalStore, type ReactNode } from "react";

const subscribe = () => () => {};

/**
 * Renders a scene only in the browser. A stage picks its wide or compact
 * design by measuring its container, which the server cannot do: rendered on
 * the server, a phone would paint the wide design for a frame and then swap.
 * `ratio` (width / height of the wide design) holds the space meanwhile.
 */
export function ClientStage({ ratio, children }: { ratio: number; children: ReactNode }) {
  const mounted = useSyncExternalStore(subscribe, () => true, () => false);
  return mounted ? <>{children}</> : <div style={{ aspectRatio: ratio, width: "100%" }} aria-hidden="true" />;
}
