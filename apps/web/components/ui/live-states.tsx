import Link from "next/link";
import { routes } from "@/lib/routes";
import { Notice } from "./notice";

/** Shown instead of data when no repository is connected. */
export function ConnectFirst({ children }: { children: React.ReactNode }) {
  return (
    <Notice
      tone="info"
      title="Connect a repository first"
      actions={
        <Link className="button button-secondary" href={routes.connectRepository}>
          Connect a repository
        </Link>
      }
    >
      {children}
    </Notice>
  );
}

export function LoadError({ title, message, onRetry }: { title: string; message: string; onRetry: () => void }) {
  return (
    <Notice
      tone="danger"
      title={title}
      actions={
        <button type="button" className="button button-secondary" onClick={onRetry}>
          Try again
        </button>
      }
    >
      {message}
    </Notice>
  );
}

/** A table-shaped placeholder, so the page doesn't jump when rows arrive. */
export function TableSkeleton({ label, rows = 4 }: { label: string; rows?: number }) {
  return (
    <div className="card skeleton-card" role="status" aria-label={label}>
      {Array.from({ length: rows }, (_, i) => (
        <span key={i} className="skeleton" style={{ inlineSize: "100%", blockSize: 40 }} />
      ))}
    </div>
  );
}
