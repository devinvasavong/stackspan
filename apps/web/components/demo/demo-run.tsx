"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { api, type LiveRun } from "@/lib/api";
import { demoRoutes, demoScenarios, loadRecording } from "@/lib/demo";
import { runProgress } from "@/lib/run-format";
import { RunSections, type RunTab } from "../run/live-run";
import { runState } from "../run/live-runs";
import { RunModeContext } from "../run/run-mode";
import { LoadError, TableSkeleton } from "../ui/live-states";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Badge } from "../ui/status";
import { routes } from "@/lib/routes";

const IN_PROGRESS: LiveRun["status"][] = ["queued", "analyzed", "planned", "dispatching", "executing"];

const scenarioFor = (run: LiveRun) =>
  demoScenarios.find((s) => run.head_ref.startsWith(`demo/${s.id}-`)) ?? null;

const dateTime = (seconds: number) =>
  new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(new Date(seconds * 1000));

/** What the run is doing, for a visitor: nothing here can act on it. */
function VisitorNotice({ run }: { run: LiveRun }) {
  const state = runState[run.status];
  const going = IN_PROGRESS.includes(run.status);
  const detail =
    run.waiting?.reason ??
    run.limit?.message ??
    (run.status === "blocked" || run.status === "checks_failed"
      ? "The release gate keeps this commit from release. The Overview tab shows which requirement isn't met, with its evidence."
      : run.status === "awaiting_approval"
        ? "Every required check passed with evidence that counts. A maintainer of the sandbox decides; visitors can't approve."
        : run.status === "superseded"
          ? "A newer run of this scenario replaced it."
          : going
            ? "This page updates by itself while the run goes on."
            : null);
  const tone = state.tone === "danger" ? "danger" : state.tone === "success" ? "success" : "info";
  return (
    <Notice
      tone={tone}
      title={`${state.label}: ${runProgress(run)}`}
      actions={
        run.superseded_by ? (
          <Link className="button button-secondary" href={demoRoutes.run(run.superseded_by)}>
            Newest run
          </Link>
        ) : undefined
      }
    >
      {detail}
    </Notice>
  );
}

function DemoFrame({ run, tab, label, tabBase }: { run: LiveRun; tab: RunTab; label: React.ReactNode; tabBase?: string }) {
  const scenario = scenarioFor(run);
  return (
    <RunModeContext.Provider value={{ href: demoRoutes.run, readOnly: true, tabBase }}>
      <PageHeader
        title={scenario ? `Scenario ${scenario.id.toUpperCase()}: ${scenario.title}` : run.title}
        description={
          <span className="demo-run-meta">
            {label}
            <span>
              Pull request #{run.number} in <span className="mono">{run.repository}</span>
            </span>
          </span>
        }
        actions={
          <Link className="button button-secondary" href={routes.demo}>
            All scenarios
          </Link>
        }
      />
      <VisitorNotice run={run} />
      <RunSections run={run} tab={tab} repositoryId={0} onUpdated={() => {}} />
    </RunModeContext.Provider>
  );
}

/** A live demo run, checked every 5 seconds while it goes on. */
export function DemoRun({ runId, tab }: { runId: string; tab: RunTab }) {
  const [run, setRun] = useState<LiveRun | null>(null);
  const [error, setError] = useState<{ status: number; message: string } | null>(null);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let tries = 0;
    const load = async () => {
      const result = await api.demoRun(runId);
      if (stopped) return;
      if (!result.ok) {
        setError({ status: result.status, message: result.data.message });
        return;
      }
      setRun(result.data.run);
      setError(null);
      // About 40 minutes at most: longer than any run's time limit.
      if (IN_PROGRESS.includes(result.data.run.status) && ++tries < 480) {
        timer = setTimeout(load, document.hidden ? 15000 : 5000);
      }
    };
    load();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [runId]);

  if (error) {
    return (
      <>
        <PageHeader title="Demo run" />
        {error.status === 404 ? (
          <Notice tone="warning" title="Run not found">
            There&apos;s no demo run with this id. <Link className="text-link" href={routes.demo}>See the scenarios</Link>.
          </Notice>
        ) : (
          <LoadError title="Couldn't load the run" message={error.message} onRetry={() => location.reload()} />
        )}
      </>
    );
  }
  if (!run) {
    return (
      <>
        <PageHeader title="Demo run" />
        <TableSkeleton label="Loading the run" rows={3} />
      </>
    );
  }
  return (
    <DemoFrame
      run={run}
      tab={tab}
      label={
        <>
          <Badge variant="accent">Live</Badge>
          <span>Started {dateTime(run.created_at)}</span>
        </>
      }
    />
  );
}

/** A saved real run, replayed. Labeled so it's never taken for a live one. */
export function DemoRecording({ scenario, tab }: { scenario: string; tab: RunTab }) {
  const [state, setState] = useState<{ kind: "loading" } | { kind: "missing" } | { kind: "ready"; run: LiveRun; at: number }>({
    kind: "loading",
  });
  useEffect(() => {
    loadRecording(scenario).then((r) => setState(r ? { kind: "ready", run: r.run, at: r.recorded_at } : { kind: "missing" }));
  }, [scenario]);

  if (state.kind === "loading") {
    return (
      <>
        <PageHeader title="Recorded run" />
        <TableSkeleton label="Loading the recording" rows={3} />
      </>
    );
  }
  if (state.kind === "missing") {
    return (
      <>
        <PageHeader title="Recorded run" />
        <Notice tone="warning" title="No recording for this scenario">
          <Link className="text-link" href={routes.demo}>Launch it live</Link> instead.
        </Notice>
      </>
    );
  }
  return (
    <>
      <Notice tone="warning" title="Recorded, not live">
        This is a saved copy of a real run from {dateTime(state.at)}. Nothing on this page is running now, and it doesn&apos;t update.
      </Notice>
      <DemoFrame
        run={state.run}
        tab={tab}
        tabBase={demoRoutes.recording(scenario)}
        label={
          <>
            <Badge variant="outline">Recorded</Badge>
            <span>Ran {dateTime(state.run.created_at)}</span>
          </>
        }
      />
    </>
  );
}
