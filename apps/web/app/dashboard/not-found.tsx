import Link from "next/link";
import { routes } from "@/lib/routes";

/** A dashboard page asked for something that doesn't exist, such as an unknown run. The dashboard layout supplies the shell. */
export default function DashboardNotFound() {
  return (
    <div className="not-found">
      <h1 id="page-title">Page not found</h1>
      <p>This run or page doesn&rsquo;t exist.</p>
      <Link className="button button-secondary" href={routes.runs}>
        Go to runs
      </Link>
    </div>
  );
}
