import Link from "next/link";
import type { ReactNode } from "react";
import { IconChevronRight } from "../icons";

type CardProps = {
  title: ReactNode;
  /** Heading level, so each page keeps a coherent outline. */
  as?: "h2" | "h3";
  id?: string;
  /** Link to the full view, shown as a chevron in the header. */
  href?: string;
  hrefLabel?: string;
  actions?: ReactNode;
  footer?: ReactNode;
  flush?: boolean;
  children: ReactNode;
};

export function Card({ title, as: Heading = "h2", id, href, hrefLabel, actions, footer, flush, children }: CardProps) {
  const headingId = id ? `${id}-title` : undefined;
  return (
    <section className="card" id={id} aria-labelledby={headingId}>
      <header className="card-header">
        <Heading className="card-title" id={headingId}>
          {title}
        </Heading>
        {actions && <div className="card-actions">{actions}</div>}
        {href && (
          <Link className="icon-button" href={href} aria-label={hrefLabel ?? "View all"}>
            <IconChevronRight size={16} />
          </Link>
        )}
      </header>
      <div className={flush ? "card-body-flush" : "card-body"}>{children}</div>
      {footer && <footer className="card-footer">{footer}</footer>}
    </section>
  );
}
