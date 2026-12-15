import Link from "next/link";
import { routes } from "@/lib/routes";
import "./landing.css";

/** Any address the site doesn't have. Dashboard pages have their own (app/dashboard/not-found.tsx). */
export default function NotFound() {
  return (
    <div className="landing ln-missing">
      <main className="ln-wrap">
        <p className="ln-eyebrow">404</p>
        <h1>This page doesn&rsquo;t exist</h1>
        <div className="ln-actions">
          <Link className="ln-button ln-button-dark" href={routes.home}>
            Go to the home page
          </Link>
          <Link className="ln-button ln-button-accent" href={routes.overview}>
            Open the dashboard
          </Link>
        </div>
      </main>
    </div>
  );
}
