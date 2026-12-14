import type { Metadata } from "next";
import Link from "next/link";
import { IconPlay } from "@/components/icons";
import { RunTable } from "@/components/run/run-table";
import { PageHeader } from "@/components/ui/page-header";
import { routes } from "@/lib/routes";
import { runs } from "@/lib/sample-data";
import { runStatus, type Tone } from "@/lib/status";

export const metadata: Metadata = { title: "Runs" };

const filters: { key: string; label: string; tones?: Tone[] }[] = [
  { key: "all", label: "All" },
  { key: "active", label: "Active", tones: ["progress", "pending"] },
  { key: "ready", label: "Release-ready", tones: ["success"] },
  { key: "blocked", label: "Blocked or failed", tones: ["danger"] },
];

// Data source: GET /runs (PRD §11).
export default async function RunsPage({ searchParams }: { searchParams: Promise<{ status?: string }> }) {
  const { status = "all" } = await searchParams;
  const active = filters.find((f) => f.key === status) ?? filters[0];
  const matches = (tones?: Tone[]) => (tones ? runs.filter((r) => tones.includes(runStatus[r.status].tone)) : runs);
  const visible = matches(active.tones);

  return (
    <>
      <PageHeader
        title="Runs"
        actions={
          <Link className="button button-primary" href={routes.demo}>
            <IconPlay size={14} /> Run a scenario
          </Link>
        }
      />

      <div className="toolbar">
        <nav className="segmented" aria-label="Filter runs">
          {filters.map((filter) => (
            <Link
              key={filter.key}
              href={filter.key === "all" ? routes.runs : `${routes.runs}?status=${filter.key}`}
              aria-current={filter.key === active.key ? "page" : undefined}
            >
              {filter.label} <span className="count">{matches(filter.tones).length}</span>
            </Link>
          ))}
        </nav>
      </div>

      <section className="card" aria-labelledby="page-title">
        {visible.length > 0 ? (
          <RunTable runs={visible} label={`${active.label} runs`} />
        ) : (
          <div className="empty">
            <p>No {active.label.toLowerCase()} runs.</p>
            <Link className="text-link" href={routes.runs}>
              Show all runs
            </Link>
          </div>
        )}
      </section>
    </>
  );
}
