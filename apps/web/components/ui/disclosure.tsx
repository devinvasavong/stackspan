import type { ReactNode } from "react";
import { IconChevronRight } from "../icons";

/** Collapsible row (native details/summary), in the style of Vercel's deployment sections. */
export function Disclosure({
  title,
  meta,
  status,
  open,
  id,
  children,
}: {
  title: string;
  meta?: ReactNode;
  status?: ReactNode;
  open?: boolean;
  id?: string;
  children: ReactNode;
}) {
  return (
    <details className="disclosure" open={open} id={id}>
      <summary>
        <IconChevronRight size={14} className="disclosure-chevron" />
        <span className="disclosure-title">{title}</span>
        {meta && <span className="disclosure-meta">{meta}</span>}
        {status}
      </summary>
      <div className="disclosure-body">{children}</div>
    </details>
  );
}
