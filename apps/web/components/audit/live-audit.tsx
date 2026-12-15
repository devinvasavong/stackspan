"use client";

import { useMemo } from "react";
import { api, type LiveRun } from "@/lib/api";
import { useRepository } from "@/lib/use-repository";
import { ActivityLog, type LogEntry } from "../run/run-activity";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { PageHeader } from "../ui/page-header";

const header = (
  <PageHeader
    title="Audit log"
    description="Every decision, check and approval across this repository's runs, newest first. Stackspan records these as they happen; nothing here can be edited."
  />
);

/** Each run's events, merged into one log for the repository (FR-15). */
function entries(runs: LiveRun[]): LogEntry[] {
  return runs
    .flatMap((run) =>
      (run.events ?? []).map((e) => ({
        e,
        repository: run.repository,
        run: { id: run.id, label: `#${run.number} ${run.title}` },
      })),
    )
    .sort((a, b) => b.e.at - a.e.at);
}

export function LiveAudit() {
  const [state, reload] = useRepository((session) => api.runs(session.repository_id));
  const rows = useMemo(() => (state.kind === "ready" ? entries(state.data.runs) : []), [state]);

  if (state.kind === "loading") {
    return (
      <>
        {header}
        <TableSkeleton label="Loading the audit log" rows={6} />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        {header}
        <ConnectFirst>The audit log covers the connected repository&apos;s runs.</ConnectFirst>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        {header}
        <LoadError title="Couldn't load the audit log" message={state.message} onRetry={reload} />
      </>
    );
  }
  return (
    <>
      {header}
      <ActivityLog title="Events" entries={rows} empty="Nothing recorded yet. Events appear here once a pull request starts a run." />
    </>
  );
}
