"use client";

import Link from "next/link";
import { api, type ApiResult, type LiveRun, type PolicyDocument, type Session, type Usage } from "@/lib/api";
import { routes } from "@/lib/routes";
import { conditionLabels, toolLabels } from "@/lib/run-format";
import { useRepository } from "@/lib/use-repository";
import { IconPlay } from "../icons";
import { RunRows } from "../run/live-runs";
import { Card } from "../ui/card";
import { LoadError, TableSkeleton } from "../ui/live-states";
import { UsageList } from "../ui/meter";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Badge } from "../ui/status";

type Overview = { runs: LiveRun[]; policy: { version: number | null; document: PolicyDocument } | null; usage: Usage | null };

const ACTIVE = new Set<LiveRun["status"]>(["queued", "analyzed", "planned", "dispatching", "executing"]);
const NEEDS_APPROVAL = new Set<LiveRun["status"]>(["awaiting_approval", "checks_passed"]);
const FAILED = new Set<LiveRun["status"]>(["analysis_failed", "dispatch_failed", "checks_failed", "blocked", "rejected", "limit_reached"]);

/** Runs, the active policy and today's usage, in one load. Only the runs are required. */
async function load(session: Session): Promise<ApiResult<Overview>> {
  const [runs, policies, usage] = await Promise.all([
    api.runs(session.repository_id),
    api.policies(session.repository_id),
    api.usage(session.repository_id),
  ]);
  if (!runs.ok) return runs;
  const saved = policies.ok ? policies.data.versions[0] : undefined;
  const policy = saved
    ? { version: saved.version, document: saved.policy }
    : policies.ok
      ? { version: null, document: policies.data.starter }
      : null;
  return { ok: true, status: 200, data: { runs: runs.data.runs, policy, usage: usage.ok ? usage.data : null } };
}

const header = (
  <PageHeader
    title="Overview"
    actions={
      <Link className="button button-secondary" href={routes.demo}>
        <IconPlay size={14} /> Try a scenario
      </Link>
    }
  />
);

export function LiveOverview() {
  const [state, reload] = useRepository(load);

  if (state.kind === "loading") {
    return (
      <>
        {header}
        <TableSkeleton label="Loading the overview" rows={5} />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        <PageHeader title="Overview" />
        <Notice
          tone="info"
          title="Connect a repository to start"
          actions={
            <>
              <Link className="button button-primary" href={routes.connectRepository}>
                Connect a repository
              </Link>
              <Link className="button button-secondary" href={routes.demo}>
                Watch the demo
              </Link>
            </>
          }
        >
          Stackspan plans the checks each pull request needs, runs them in GitHub Actions, and holds the release until the evidence and a
          maintainer agree.
        </Notice>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        {header}
        <LoadError title="Couldn't load the overview" message={state.message} onRetry={reload} />
      </>
    );
  }

  const { runs, policy, usage } = state.data;
  const live = runs.filter((r) => r.status !== "superseded");
  const day = Date.now() / 1000 - 24 * 3600;
  const kpis = [
    { label: "Runs in 24 hours", value: live.filter((r) => r.created_at >= day).length, href: routes.runs },
    { label: "In progress", value: live.filter((r) => ACTIVE.has(r.status)).length, href: `${routes.runs}?status=active` },
    { label: "Needs approval", value: live.filter((r) => NEEDS_APPROVAL.has(r.status)).length, href: `${routes.runs}?status=approval` },
    { label: "Failed or blocked", value: live.filter((r) => FAILED.has(r.status)).length, href: `${routes.runs}?status=failed` },
  ];

  return (
    <>
      {header}

      <dl className="kpis" aria-label="Runs">
        {kpis.map((kpi) => (
          <div className="kpi" key={kpi.label}>
            <dt>
              <Link className="kpi-link" href={kpi.href}>
                {kpi.label}
              </Link>
            </dt>
            <dd>{kpi.value}</dd>
          </div>
        ))}
      </dl>

      <Card title="Recent runs" id="recent-runs" href={routes.runs} hrefLabel="All runs" flush>
        {runs.length ? (
          <RunRows runs={runs.slice(0, 5)} />
        ) : (
          <p className="empty-inline muted">No runs yet. Open or push to a pull request in {state.session.repository}.</p>
        )}
      </Card>

      <div className="overview-grid">
        {policy ? (
          <Card
            title={
              <>
                Release policy {policy.version ? <Badge>v{policy.version}</Badge> : <Badge variant="outline">Starter</Badge>}
              </>
            }
            id="policy-summary"
            href={routes.policy}
            hrefLabel="Edit policy"
            flush
          >
            <ul className="list">
              <li>
                <div className="list-main">
                  <span className="list-title">Always required</span>
                  <span className="list-sub">{policy.document.release.required_checks.map((c) => toolLabels[c] ?? c).join(", ") || "None"}</span>
                </div>
                <span className="muted">{policy.document.release.required_checks.length}</span>
              </li>
              <li>
                <div className="list-main">
                  <span className="list-title">Required when</span>
                  <span className="list-sub">
                    {policy.document.release.conditions.map((c) => conditionLabels[c.when] ?? c.when).join(", ") || "No conditions"}
                  </span>
                </div>
                <span className="muted">{policy.document.release.conditions.length}</span>
              </li>
              <li>
                <div className="list-main">
                  <span className="list-title">Approval</span>
                  <span className="list-sub">Repository {policy.document.release.approval.authorized_role}s approve each release</span>
                </div>
              </li>
            </ul>
          </Card>
        ) : null}

        {usage ? (
          <Card title="Usage today" id="usage-summary" href={routes.usage} hrefLabel="Usage details" flush>
            <UsageList
              label="Usage today"
              items={[
                { label: "Runs in progress", used: usage.usage.active_runs, max: usage.limits.max_active_runs },
                { label: "GitHub Actions runs", used: usage.usage.checks_today, max: usage.limits.checks_per_day },
                ...(usage.usage.model_enabled
                  ? [{ label: "Model calls", used: usage.usage.model_calls_today, max: usage.limits.model_calls_per_day }]
                  : []),
              ]}
            />
          </Card>
        ) : null}
      </div>
    </>
  );
}
