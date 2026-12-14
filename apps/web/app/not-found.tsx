import Link from "next/link";
import { AppShell } from "@/components/shell/app-shell";
import { routes } from "@/lib/routes";

export default function NotFound() {
  return (
    <AppShell>
      <div className="not-found">
        <h1 id="page-title">Page not found</h1>
        <p>This run or page doesn&rsquo;t exist in the sample workspace.</p>
        <Link className="button button-secondary" href={routes.runs}>
          Go to runs
        </Link>
      </div>
    </AppShell>
  );
}
