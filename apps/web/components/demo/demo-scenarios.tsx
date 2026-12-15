"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { api, type DemoListing } from "@/lib/api";
import { demoRoutes, demoScenarios, loadRecording } from "@/lib/demo";
import { runProgress } from "@/lib/run-format";
import { runState } from "../run/live-runs";
import { LoadError, TableSkeleton } from "../ui/live-states";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Badge, Status } from "../ui/status";

const header = (
  <PageHeader
    title="Demo scenarios"
    description="Three prepared changes to a sample storefront, judged by the same release policy. No GitHub account needed."
  />
);

/** The public demo (FR-16): launch a scenario live, or replay a recorded real run. */
export function DemoScenarios() {
  const router = useRouter();
  const [listing, setListing] = useState<DemoListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [recorded, setRecorded] = useState<Record<string, number>>({});
  const [launching, setLaunching] = useState<string | null>(null);
  const [failure, setFailure] = useState<{ scenario: string; message: string; runId?: string } | null>(null);

  const load = useCallback(async () => {
    const result = await api.demo();
    if (result.ok) {
      setListing(result.data);
      setError(null);
    } else setError(result.data.message);
  }, []);

  useEffect(() => {
    load();
    Promise.all(demoScenarios.map(async (s) => [s.id, (await loadRecording(s.id))?.recorded_at] as const)).then((found) =>
      setRecorded(Object.fromEntries(found.filter(([, at]) => at !== undefined)) as Record<string, number>),
    );
  }, [load]);

  // A scenario that's running finishes on its own: check back while one is.
  const running = listing?.scenarios.some((s) => s.running) ?? false;
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => !document.hidden && load(), 10000);
    return () => clearInterval(timer);
  }, [running, load]);

  async function launch(scenario: string) {
    if (launching) return;
    setLaunching(scenario);
    setFailure(null);
    const result = await api.launchDemo(scenario);
    if (result.ok) {
      router.push(demoRoutes.run(result.data.run.id));
      return;
    }
    setLaunching(null);
    setFailure({ scenario, message: result.data.message, runId: result.data.run_id });
  }

  if (!listing && !error) {
    return (
      <>
        {header}
        <TableSkeleton label="Loading the scenarios" rows={3} />
      </>
    );
  }

  const live = listing?.available ?? false;
  const left = listing?.launches_per_day !== undefined ? Math.max(0, listing.launches_per_day - (listing.launches_today ?? 0)) : null;

  return (
    <>
      {header}
      {error ? <LoadError title="Couldn't reach the live demo" message={`${error} Recorded runs below still work.`} onRetry={load} /> : null}
      <Notice tone="info" title={live ? "Live runs are real" : "Live runs are off right now"}>
        {live ? (
          <>
            <strong>Launch</strong> runs the scenario&apos;s pull request through Stackspan again: real change analysis, a real plan and
            real GitHub Actions checks in a disposable sandbox repository. A scenario runs once at a time
            {left !== null ? `, and ${left} of ${listing?.launches_per_day} launches are left today (UTC)` : ""}.{" "}
          </>
        ) : (
          "This server isn't set up to launch scenarios. "
        )}
        <strong>Recorded</strong> runs are saved copies of earlier live runs, labeled with when they ran.
      </Notice>

      <ul className="tile-grid tile-grid-3">
        {demoScenarios.map((scenario) => {
          const entry = listing?.scenarios.find((s) => s.id === scenario.id);
          const run = entry?.latest_run ?? null;
          const status = run ? runState[run.status] : null;
          const recordedAt = recorded[scenario.id];
          const busy = launching === scenario.id;
          return (
            <li className="tile" key={scenario.id}>
              <div className="tile-head">
                <span className="scenario-letter" aria-hidden="true">
                  {scenario.id.toUpperCase()}
                </span>
                {entry?.running ? <Badge variant="accent">Running</Badge> : null}
              </div>
              <h2>
                <span className="visually-hidden">Scenario {scenario.id.toUpperCase()}: </span>
                {scenario.title}
              </h2>
              <dl className="tile-facts">
                <div>
                  <dt>Change</dt>
                  <dd>{scenario.change}</dd>
                </div>
                <div>
                  <dt>Expected</dt>
                  <dd>{scenario.expected}</dd>
                </div>
                {run && status ? (
                  <div>
                    <dt>Latest live run</dt>
                    <dd className="demo-latest">
                      <Status tone={status.tone} label={status.label} />
                      <span className="cell-sub">{runProgress(run)}</span>
                    </dd>
                  </div>
                ) : null}
              </dl>
              {failure?.scenario === scenario.id ? (
                <p className="field-error" role="alert">
                  {failure.message}{" "}
                  {failure.runId ? (
                    <Link className="text-link" href={demoRoutes.run(failure.runId)}>
                      Watch it
                    </Link>
                  ) : null}
                </p>
              ) : null}
              <div className="tile-actions">
                {live ? (
                  <button
                    className="button button-secondary button-sm"
                    type="button"
                    onClick={() => launch(scenario.id)}
                    aria-disabled={entry?.running || launching !== null || undefined}
                  >
                    {busy ? <span className="button-spinner" aria-hidden="true" /> : null}
                    {busy ? "Launching…" : "Launch"}
                    <span className="visually-hidden"> scenario {scenario.id.toUpperCase()}</span>
                  </button>
                ) : null}
                {run ? (
                  <Link className="button button-secondary button-sm" href={demoRoutes.run(run.id)}>
                    {entry?.running ? "Watch" : "Latest run"}
                    <span className="visually-hidden"> for scenario {scenario.id.toUpperCase()}</span>
                  </Link>
                ) : null}
                {recordedAt ? (
                  <Link className="button button-secondary button-sm" href={demoRoutes.recording(scenario.id)}>
                    Recorded run<span className="visually-hidden"> for scenario {scenario.id.toUpperCase()}</span>
                  </Link>
                ) : null}
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}
