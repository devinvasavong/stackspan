"use client";

import Link from "next/link";
import { api } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { Card } from "../ui/card";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Status } from "../ui/status";
import { runState, triggerLabel } from "./live-runs";

/** One run from a pull request event (PRD §6.3). */
export function LiveRunDetail({ runId }: { runId: string }) {
  const [state, reload] = useRepository((session) => api.run(session.repository_id, runId));

  if (state.kind === "loading") {
    return (
      <>
        <PageHeader title="Run" />
        <TableSkeleton label="Loading the run" rows={3} />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        <PageHeader title="Run" />
        <ConnectFirst>Runs belong to the connected repository.</ConnectFirst>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        <PageHeader title="Run" />
        {state.status === 404 ? (
          <Notice
            tone="warning"
            title="Run not found"
            actions={
              <Link className="button button-secondary" href={routes.runs}>
                All runs
              </Link>
            }
          >
            There&apos;s no run with this id in the connected repository.
          </Notice>
        ) : (
          <LoadError title="Couldn't load the run" message={state.message} onRetry={reload} />
        )}
      </>
    );
  }

  const run = state.data.run;
  const status = runState[run.status];
  const time = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(new Date(run.created_at * 1000));
  const pullUrl = `https://github.com/${run.repository}/pull/${run.number}`;

  return (
    <>
      <PageHeader
        title={`#${run.number} ${run.title}`}
        meta={
          <>
            <Status tone={status.tone} label={status.label} />
            <span className="mono">{run.head_sha.slice(0, 7)}</span>
            <span>{run.head_ref}</span>
          </>
        }
        actions={
          <a className="button button-secondary" href={pullUrl} target="_blank" rel="noreferrer">
            Open pull request
          </a>
        }
      />

      {run.superseded_by ? (
        <Notice
          tone="info"
          title="A newer commit replaced this run"
          actions={
            <Link className="button button-secondary" href={routes.run(run.superseded_by)}>
              Open the newer run
            </Link>
          }
        >
          Results for this commit can&apos;t approve a release.
        </Notice>
      ) : (
        <Notice tone="info" title="Waiting for change analysis">
          This run is pinned to its commit and queued. Change analysis, planning and checks are the next steps being built.
        </Notice>
      )}

      <Card title="Details">
        <dl className="detail-list">
          <dt>Repository</dt>
          <dd className="mono">{run.repository}</dd>
          <dt>Commit</dt>
          <dd className="mono">{run.head_sha}</dd>
          <dt>Branch</dt>
          <dd className="mono">{run.head_ref}</dd>
          <dt>Trigger</dt>
          <dd>
            {triggerLabel(run.trigger)} by {run.sender}
          </dd>
          <dt>Started</dt>
          <dd>{time}</dd>
          <dt>Run id</dt>
          <dd className="mono">{run.id}</dd>
        </dl>
      </Card>
    </>
  );
}
