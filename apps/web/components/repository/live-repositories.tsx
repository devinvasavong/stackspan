"use client";

import Link from "next/link";
import { api, type ApiResult, type Session } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { IconPlus, IconRepo } from "../icons";
import { relative, runState } from "../run/live-runs";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { PageHeader } from "../ui/page-header";
import { Badge, Status } from "../ui/status";

/** Everything Stackspan knows about the connected repository, each part loaded on its own. */
async function loadRepository(session: Session) {
  const id = session.repository_id;
  const [templates, policies, target, events, runs] = await Promise.all([
    api.templates(),
    api.policies(id),
    api.previewTarget(id),
    api.events(id),
    api.runs(id),
  ]);
  return { ok: true as const, status: 200, data: { templates, policies, target, events, runs } };
}

/** One message for a part that couldn't load, so the rest of the card still shows. */
function unavailable(result: ApiResult<unknown>) {
  return result.ok ? null : <span className="muted">Couldn&apos;t check: {result.data.message}</span>;
}

// Data source: the session's repository and its per-repository APIs (FR-01).
export function LiveRepositories() {
  const [state, reload] = useRepository(loadRepository);
  const header = (
    <PageHeader
      title="Repositories"
      actions={
        <>
          {state.kind === "ready" ? (
            <button type="button" className="button button-secondary" onClick={reload}>
              Refresh
            </button>
          ) : null}
          <Link className="button button-primary" href={routes.connectRepository}>
            <IconPlus size={16} /> Connect repository
          </Link>
        </>
      }
    />
  );

  if (state.kind === "loading") {
    return (
      <>
        {header}
        <TableSkeleton label="Loading the repository" rows={5} />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        {header}
        <ConnectFirst>Stackspan checks pull requests in a repository where its GitHub App is installed.</ConnectFirst>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        {header}
        <LoadError title="Couldn't load the repository" message={state.message} onRetry={reload} />
      </>
    );
  }

  const { session } = state;
  const { templates, policies, target, events, runs } = state.data;
  const files = templates.ok && templates.data.templates.status === "checked" ? templates.data.templates.files : null;
  const missing = files?.filter((f) => !f.present) ?? [];
  const latestPolicy = policies.ok ? policies.data.versions.reduce<number | null>((v, p) => Math.max(v ?? 0, p.version), null) : null;
  const preview = target.ok && target.data.target?.valid ? target.data.target : null;
  const lastEvent = events.ok ? events.data.last_event : null;
  const runList = runs.ok ? runs.data.runs : [];
  const latestRun = runList[0];

  return (
    <>
      {header}
      <div className="stack">
        <section className="card" aria-labelledby="repo-title">
          <header className="card-header">
            <h2 className="card-title" id="repo-title">
              <IconRepo size={16} /> <span className="mono">{session.repository}</span>
            </h2>
            {latestPolicy ? <Badge>Policy v{latestPolicy}</Badge> : <Badge variant="outline">No policy saved</Badge>}
          </header>
          <dl className="details">
            <div>
              <dt>GitHub App</dt>
              <dd>
                <Status tone="success" label="Installed" />
              </dd>
            </div>
            <div>
              <dt>Connected by</dt>
              <dd>{session.login}</dd>
            </div>
            <div>
              <dt>Default branch</dt>
              <dd className="mono">{session.default_branch}</dd>
            </div>
            <div>
              <dt>Workflow templates</dt>
              <dd>
                {unavailable(templates) ??
                  (templates.ok && templates.data.templates.status === "unavailable" ? (
                    <span className="muted">Couldn&apos;t check: {templates.data.templates.message}</span>
                  ) : files ? (
                    <Status
                      tone={missing.length ? "pending" : "success"}
                      label={missing.length ? `${missing.length} of ${files.length} missing` : `${files.length} of ${files.length} on ${session.default_branch}`}
                    />
                  ) : null)}
              </dd>
            </div>
            <div>
              <dt>Release policy</dt>
              <dd>
                {unavailable(policies) ?? (
                  <Link className="text-link" href={routes.policy}>
                    {latestPolicy ? `Version ${latestPolicy}` : "Using the recommended policy"}
                  </Link>
                )}
              </dd>
            </div>
            <div>
              <dt>Preview target</dt>
              <dd>
                {unavailable(target) ??
                  (preview ? (
                    <span className="mono">{preview.preview_url}</span>
                  ) : (
                    <Link className="text-link" href={routes.previewTarget}>
                      Not set up
                    </Link>
                  ))}
              </dd>
            </div>
            <div>
              <dt>Pull request events</dt>
              <dd>
                {unavailable(events) ??
                  (events.ok && !events.data.webhooks_configured ? (
                    <Status tone="danger" label="Webhook secret not set on the API" />
                  ) : lastEvent ? (
                    <span>
                      Last received{" "}
                      <time dateTime={new Date(lastEvent.received_at * 1000).toISOString()}>{relative(lastEvent.received_at)}</time> · #
                      {lastEvent.event.number}
                    </span>
                  ) : (
                    <Status tone="pending" label="None received yet" />
                  ))}
              </dd>
            </div>
            <div>
              <dt>Runs</dt>
              <dd>
                {unavailable(runs) ??
                  (latestRun ? (
                    <span className="repo-latest-run">
                      <Link className="text-link" href={routes.run(latestRun.id)}>
                        #{latestRun.number} {latestRun.title}
                      </Link>
                      <Status tone={runState[latestRun.status].tone} label={runState[latestRun.status].label} />
                    </span>
                  ) : (
                    <span className="muted">No runs yet</span>
                  ))}
              </dd>
            </div>
          </dl>
          {missing.length > 0 && (
            <footer className="card-footer">
              Add <span className="mono">{missing.map((t) => t.path).join(", ")}</span> to {session.default_branch}.{" "}
              <Link className="text-link" href={routes.connectRepository}>
                See setup
              </Link>
            </footer>
          )}
        </section>
      </div>
    </>
  );
}
