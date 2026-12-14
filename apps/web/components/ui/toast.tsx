"use client";

import { useEffect, useRef, useSyncExternalStore } from "react";
import { IconCheck, IconX } from "../icons";

/**
 * Short confirmations, bottom right, like Vercel's "Alert rule created
 * successfully". Only for successes the user can also see on the page: errors
 * stay inline next to what failed, and never disappear by themselves.
 *
 * Call `toast("Saved version 3")` from anywhere; `<Toaster />` renders them.
 */
type Toast = { id: number; message: string };

const DURATION_MS = 5000;
let toasts: Toast[] = [];
let nextId = 1;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((listener) => listener());

export function toast(message: string) {
  toasts = [...toasts.slice(-2), { id: nextId++, message }];
  emit();
}

function dismiss(id: number) {
  toasts = toasts.filter((t) => t.id !== id);
  emit();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const empty: Toast[] = [];

export function Toaster() {
  const list = useSyncExternalStore(subscribe, () => toasts, () => empty);
  // The live region exists before any message, so screen readers announce each one.
  return (
    <section className="toaster" aria-label="Notifications">
      <ol role="status" aria-live="polite">
        {list.map((t) => (
          <ToastItem key={t.id} toast={t} />
        ))}
      </ol>
    </section>
  );
}

function ToastItem({ toast }: { toast: Toast }) {
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const start = () => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => dismiss(toast.id), DURATION_MS);
  };
  const stop = () => clearTimeout(timer.current);

  useEffect(() => {
    start();
    // Pause while the tab is hidden: a confirmation nobody saw isn't one.
    const onVisibility = () => (document.hidden ? stop() : start());
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, []);

  return (
    <li className="toast" onPointerEnter={stop} onPointerLeave={start} onFocus={stop} onBlur={start}>
      <span className="toast-icon" aria-hidden="true">
        <IconCheck size={12} strokeWidth={3} />
      </span>
      <p>{toast.message}</p>
      <button type="button" className="toast-dismiss" onClick={() => dismiss(toast.id)} aria-label="Dismiss notification">
        <IconX size={14} aria-hidden="true" />
      </button>
    </li>
  );
}
