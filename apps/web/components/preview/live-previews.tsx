"use client";

import Link from "next/link";
import { api } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { Card } from "../ui/card";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { PageHeader } from "../ui/page-header";
import { Status } from "../ui/status";

/**
 * Previews for the connected repository (FR-12). Deployments start once runs
 * dispatch the preview workflow; until then this shows where they will go.
 */
export function LivePreviews() {
  const [state, reload] = useRepository((session) => api.previewTarget(session.repository_id));
  const header = (
    <PageHeader
      title="Previews"
      actions={
        <Link className="button button-secondary" href={routes.previewTarget}>
          Preview target
        </Link>
      }
    />
  );

  if (state.kind === "loading") {
    return (
      <>
        {header}
        <TableSkeleton label="Loading previews" rows={2} />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        {header}
        <ConnectFirst>Previews deploy pull requests from the connected repository.</ConnectFirst>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        {header}
        <LoadError title="Couldn't load previews" message={state.message} onRetry={reload} />
      </>
    );
  }

  const target = state.data.target?.valid ? state.data.target : null;
  const variables = state.data.variables;
  const ready = variables?.status === "checked" && variables.ready;

  return (
    <>
      {header}
      <Card title="Target">
        {target ? (
          <dl className="detail-list">
            <dt>Address</dt>
            <dd className="mono">{target.preview_url}</dd>
            <dt>Amplify app</dt>
            <dd className="mono">
              {target.amplify_app_id} · {target.region}
            </dd>
            <dt>Repository variables</dt>
            <dd>
              {ready ? (
                <Status tone="success" label="All set" />
              ) : (
                <Link className="text-link" href={routes.previewTarget}>
                  Finish setting them
                </Link>
              )}
            </dd>
          </dl>
        ) : (
          <div className="empty">
            <p>No preview target yet. Choose the Amplify app and branch previews deploy to.</p>
            <Link className="button button-primary" href={routes.previewTarget}>
              Configure target
            </Link>
          </div>
        )}
      </Card>
      <Card title="Deployments">
        <p className="empty-inline muted">
          No previews yet. Each run will deploy its commit here once dispatching the preview workflow is built.
        </p>
      </Card>
    </>
  );
}
