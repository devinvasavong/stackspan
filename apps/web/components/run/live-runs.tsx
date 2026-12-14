"use client";

import Link from "next/link";
import { api, type LiveRun } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { PageHeader } from "../ui/page-header";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { Status } from "../ui/status";
import type { Tone } from "@/lib/status";

export const runState: Record<LiveRun["status"], { label: string; tone: Tone }> = {
  queued: { label: "Queued", tone: "pending" },
  analyzed: { label: "Analyzed", tone: "pending" },
  analysis_failed: { label: "Analysis failed", tone: "danger" },
  planned: { label: "Planned", tone: "pending" },
  dispatching: { label: "Dispatching", tone: "progress" },
  executing: { label: "Executing", tone: "progress" },
  dispatch_failed: { label: "Dispatch failed", tone: "danger" },
  checks_passed: { label: "Checks passed", tone: "success" },
  checks_failed: { label: "Checks failed", tone: "danger" },
  superseded: { label: "Superseded", tone: "neutral" },
};

const filters: { key: string; label: string; statuses?: LiveRun["status"][] }[] = [
  { key: "all", label: "All" },
  { key: "queued", label: "Queued", statuses: ["queued"] },
  { key: "analyzed", label: "Analyzed", statuses: ["analyzed"] },
  { key: "planned", label: "Planned", statuses: ["planned"] },
  { key: "executing", label: "Executing", statuses: ["dispatching", "executing"] },
  { key: "passed", label: "Passed", statuses: ["checks_passed"] },
  { key: "failed", label: "Failed", statuses: ["analysis_failed", "dispatch_failed", "checks_failed"] },
  { key: "superseded", label: "Superseded", statuses: ["superseded"] },
];

/** Runs created from the connected repository's pull request events. */
export function LiveRuns({ filter }: { filter: string }) {
  const [state, reload] = useRepository((session) => api.runs(session.repository_id));
  const active = filters.find((f) => f.key === filter) ?? filters[0];

  if (state.kind === "loading") {
    return (
      <>
        <PageHeader title="Runs" />
        <TableSkeleton label="Loading runs" />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        <PageHeader title="Runs" />
        <ConnectFirst>Runs start from pull requests in the connected repository.</ConnectFirst>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        <PageHeader title="Runs" />
        <LoadError title="Couldn't load runs" message={state.message} onRetry={reload} />
      </>
    );
  }

  const runs = state.data.runs;
  const matches = (statuses?: LiveRun["status"][]) => (statuses ? runs.filter((r) => statuses.includes(r.status)) : runs);
  const visible = matches(active.statuses);

  return (
    <>
      <PageHeader
        title="Runs"
        meta={<span className="mono">{state.session.repository}</span>}
        actions={
          <button type="button" className="button button-secondary" onClick={reload}>
            Refresh
          </button>
        }
      />

      {runs.length > 0 && (
        <div className="toolbar">
          <nav className="segmented" aria-label="Filter runs">
            {filters.map((f) => (
              <Link
                key={f.key}
                href={f.key === "all" ? routes.runs : `${routes.runs}?status=${f.key}`}
                aria-current={f.key === active.key ? "page" : undefined}
              >
                {f.label} <span className="count">{matches(f.statuses).length}</span>
              </Link>
            ))}
          </nav>
        </div>
      )}

      <section className="card" aria-labelledby="page-title">
        {runs.length === 0 ? (
          <div className="empty">
            <p>No runs yet. Open a pull request in {state.session.repository}, or push to one, to start a run.</p>
            <Link className="text-link" href={routes.connectRepository}>
              Check that pull request events are on
            </Link>
          </div>
        ) : visible.length === 0 ? (
          <div className="empty">
            <p>No {active.label.toLowerCase()} runs.</p>
            <Link className="text-link" href={routes.runs}>
              Show all runs
            </Link>
          </div>
        ) : (
          <div className="table-scroll" role="region" aria-label={`${active.label} runs`} tabIndex={0}>
            <table className="table table-fixed table-runs">
              <colgroup>
                <col />
                <col style={{ width: 160 }} />
                <col style={{ width: 136 }} />
                <col style={{ width: 128 }} />
                <col style={{ width: 120 }} />
              </colgroup>
              <thead>
                <tr>
                  <th scope="col">Run</th>
                  <th scope="col">Status</th>
                  <th scope="col">Trigger</th>
                  <th scope="col">Author</th>
                  <th scope="col" className="num">Started</th>
                </tr>
              </thead>
              <tbody>
                {visible.map((run) => (
                  <tr key={run.id}>
                    <td>
                      <Link className="row-link" href={routes.run(run.id)}>
                        #{run.number} {run.title}
                      </Link>
                      <div className="cell-sub">
                        <span className="mono">{run.head_sha.slice(0, 7)}</span> · {run.head_ref}
                      </div>
                    </td>
                    <td>
                      <Status tone={runState[run.status].tone} label={runState[run.status].label} />
                    </td>
                    <td className="nowrap">{triggerLabel(run.trigger)}</td>
                    <td className="nowrap">{run.sender}</td>
                    <td className="num nowrap">
                      <time dateTime={new Date(run.created_at * 1000).toISOString()}>{relative(run.created_at)}</time>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </>
  );
}

export function triggerLabel(action: string) {
  const labels: Record<string, string> = {
    opened: "Opened",
    synchronize: "Pushed",
    reopened: "Reopened",
    ready_for_review: "Ready for review",
  };
  return labels[action] ?? action;
}

export function relative(seconds: number) {
  const diff = Math.round(seconds - Date.now() / 1000);
  const format = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  const abs = Math.abs(diff);
  if (abs < 60) return format.format(diff, "second");
  if (abs < 3600) return format.format(Math.round(diff / 60), "minute");
  if (abs < 86400) return format.format(Math.round(diff / 3600), "hour");
  return format.format(Math.round(diff / 86400), "day");
}

/** The newest runs, for the overview. */
export function RecentRuns({ limit = 5 }: { limit?: number }) {
  const [state, reload] = useRepository((session) => api.runs(session.repository_id));
  if (state.kind === "loading") return <p className="empty-inline muted" role="status">Loading runs…</p>;
  if (state.kind === "disconnected") {
    return (
      <p className="empty-inline muted">
        No repository connected. <Link className="text-link" href={routes.connectRepository}>Connect one</Link> to start runs from pull requests.
      </p>
    );
  }
  if (state.kind === "error") {
    return (
      <div className="empty-inline">
        <LoadError title="Couldn't load runs" message={state.message} onRetry={reload} />
      </div>
    );
  }
  const runs = state.data.runs.slice(0, limit);
  if (runs.length === 0) {
    return <p className="empty-inline muted">No runs yet. Open or push to a pull request in {state.session.repository}.</p>;
  }
  return (
    <ol className="list">
      {runs.map((run) => (
        <li key={run.id}>
          <div className="list-main">
            <Link className="list-title row-link" href={routes.run(run.id)}>
              #{run.number} {run.title}
            </Link>
            <span className="list-sub">
              <span className="mono">{run.head_sha.slice(0, 7)}</span> · {triggerLabel(run.trigger)} by {run.sender} · {relative(run.created_at)}
            </span>
          </div>
          <Status tone={runState[run.status].tone} label={runState[run.status].label} />
        </li>
      ))}
    </ol>
  );
}
