import type { ReactNode } from "react";
import { IconAlert, IconCheck, IconInfo, IconX } from "../icons";

export type NoticeTone = "info" | "success" | "warning" | "danger";

const icons: Record<NoticeTone, ReactNode> = {
  info: <IconInfo size={16} aria-hidden="true" />,
  success: <IconCheck size={16} strokeWidth={2.5} aria-hidden="true" />,
  warning: <IconAlert size={16} aria-hidden="true" />,
  danger: <IconAlert size={16} aria-hidden="true" />,
};

/** Spoken before the title, so tone never depends on color alone. */
const spoken: Record<NoticeTone, string> = { info: "Note:", success: "Done:", warning: "Warning:", danger: "Error:" };

/**
 * An inline message next to the thing it is about, in the style of Vercel and
 * Cloudflare: a tinted box, a bold lead that says what happened, a sentence on
 * what to do next, and the fix itself as a button.
 *
 * `role` is opt-in: pass "alert" only for an error that appears in response to
 * something the user did, and "status" for a success. Messages present on load
 * need neither; the user reads them in place.
 */
export function Notice({
  tone,
  title,
  children,
  actions,
  onDismiss,
  role,
  compact = false,
  id,
}: {
  tone: NoticeTone;
  title: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
  onDismiss?: () => void;
  role?: "alert" | "status";
  compact?: boolean;
  id?: string;
}) {
  return (
    <div className={`notice notice-${tone}${compact ? " notice-compact" : ""}`} role={role} id={id}>
      <span className="notice-icon">{icons[tone]}</span>
      <div className="notice-copy">
        <p className="notice-title">
          <span className="visually-hidden">{spoken[tone]} </span>
          {title}
        </p>
        {children ? <div className="notice-body">{children}</div> : null}
      </div>
      {actions ? <div className="notice-actions">{actions}</div> : null}
      {onDismiss ? (
        <button type="button" className="notice-dismiss" onClick={onDismiss} aria-label="Dismiss">
          <IconX size={14} aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}
