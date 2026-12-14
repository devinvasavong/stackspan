"use client";

import Link from "next/link";
import { useState } from "react";
import { api, type ChangeAnalysis, type CompiledPlan, type LiveRun } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { Card } from "../ui/card";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Badge, Status } from "../ui/status";
import { toast } from "../ui/toast";
import { runState, triggerLabel } from "./live-runs";

const conditionLabels: Record<string, string> = {
  database_schema_changed: "Database schema changed",
  checkout_api_changed: "Checkout API changed",
  dependency_manifest_changed: "Dependencies changed",
};

const kindLabels: Record<ChangeAnalysis["files"][number]["kind"], string> = {
  migration: "Migration",
  dependency: "Dependency",
  workflow: "Workflow",
  test: "Test",
  docs: "Docs",
  source: "Source",
};

/** One run from a pull request event (PRD §6.3), with its change analysis. */
export function LiveRunDetail({ runId }: { runId: string }) {
  const [state, reload] = useRepository((session) => api.run(session.repository_id, runId));
  const [updated, setUpdated] = useState<LiveRun | null>(null);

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

  const run = updated?.id === runId ? updated : state.data.run;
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

      <RunNotice run={run} repositoryId={state.session.repository_id} onUpdated={setUpdated} />

      {run.plan && <PlanView plan={run.plan} />}

      {run.analysis && <AnalysisView analysis={run.analysis} repository={run.repository} sha={run.head_sha} />}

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

/** Where the run stands and the one thing to do about it, if anything. */
function RunNotice({ run, repositoryId, onUpdated }: { run: LiveRun; repositoryId: number; onUpdated: (run: LiveRun) => void }) {
  const [working, setWorking] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  async function analyze() {
    if (working) return;
    setWorking(true);
    const result = await api.analyzeRun(repositoryId, run.id);
    setWorking(false);
    if (!result.ok) {
      setFailure(result.data.message);
      return;
    }
    setFailure(null);
    onUpdated(result.data.run);
    if (result.data.run.status !== "analysis_failed") toast("Change analysis finished");
  }

  async function plan() {
    if (working) return;
    setWorking(true);
    const result = await api.planRun(repositoryId, run.id);
    setWorking(false);
    if (!result.ok) {
      setFailure(result.data.message);
      return;
    }
    setFailure(null);
    onUpdated(result.data.run);
    if (result.data.run.plan) toast(`Planned ${result.data.run.plan.nodes.length} checks`);
  }

  if (run.superseded_by) {
    return (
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
    );
  }
  if (run.status === "analysis_failed" || run.status === "queued") {
    const failed = run.status === "analysis_failed";
    return (
      <Notice
        tone={failed ? "danger" : "info"}
        role={failure ? "alert" : undefined}
        title={failed ? "Change analysis couldn't run" : "Waiting for change analysis"}
        actions={
          <button type="button" className="button button-secondary" onClick={analyze} aria-disabled={working || undefined}>
            {working ? <span className="button-spinner" aria-hidden="true" /> : null}
            {working ? "Analyzing…" : failed ? "Analyze again" : "Analyze now"}
          </button>
        }
      >
        {failure ?? run.analysis_error ?? "Intent reads the pull request's changed files and matches them to the release policy's conditions."}
      </Notice>
    );
  }
  if (run.status === "analyzed") {
    return (
      <Notice
        tone="info"
        title="Waiting for a plan"
        actions={
          <button type="button" className="button button-secondary" onClick={plan} aria-disabled={working || undefined}>
            {working ? <span className="button-spinner" aria-hidden="true" /> : null}
            {working ? "Planning…" : "Plan now"}
          </button>
        }
      >
        {failure ?? "Change analysis is done. The planner turns it and the release policy into the checks to run."}
      </Notice>
    );
  }
  if (run.plan && !run.plan.within_limits) {
    return (
      <Notice tone="danger" title="The required checks don't fit the time limit">
        This run can&apos;t start. Raise the policy&apos;s execution limit or narrow its required checks, then push again.
      </Notice>
    );
  }
  return (
    <Notice tone="info" title="Ready to run">
      The plan is validated. Dispatching its checks to GitHub Actions is the next step being built.
    </Notice>
  );
}

function AnalysisView({ analysis, repository, sha }: { analysis: ChangeAnalysis; repository: string; sha: string }) {
  const fileUrl = (path: string) => `https://github.com/${repository}/blob/${sha}/${path.split("/").map(encodeURIComponent).join("/")}`;
  const read = analysis.files.length;

  return (
    <>
      <Card title="Change analysis">
        <div className="analysis">
          <p className="analysis-totals">
            <strong>{analysis.total_files}</strong> {analysis.total_files === 1 ? "file" : "files"} changed ·{" "}
            <span className="diff-add">+{analysis.additions}</span> <span className="diff-del">−{analysis.deletions}</span>
            {read < analysis.total_files ? <span className="muted"> · {read} read</span> : null}
          </p>

          {analysis.conditions.length === 0 ? (
            <p className="muted">No policy conditions triggered. Only the checks every change needs apply.</p>
          ) : (
            <ul className="analysis-conditions" aria-label="Triggered conditions">
              {analysis.conditions.map((c) => (
                <li key={c.condition}>
                  <div className="analysis-condition-head">
                    <Badge variant="accent">{conditionLabels[c.condition] ?? c.condition}</Badge>
                    <span className="muted">{c.reason}</span>
                  </div>
                  <ul className="analysis-evidence" aria-label={`Evidence for ${conditionLabels[c.condition] ?? c.condition}`}>
                    {c.files.map((path) => (
                      <li key={path}>
                        <a className="mono" href={fileUrl(path)} target="_blank" rel="noreferrer">
                          {path}
                        </a>
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
          )}

          {analysis.uncertainty.length > 0 && (
            <Notice compact tone="warning" title="Needs a person's eye">
              <ul>
                {analysis.uncertainty.map((u) => (
                  <li key={u}>{u}</li>
                ))}
              </ul>
            </Notice>
          )}
        </div>
      </Card>

      <Card title="Changed files" flush>
        <div className="table-scroll" role="region" aria-label="Changed files" tabIndex={0}>
          <table className="table">
            <thead>
              <tr>
                <th scope="col">File</th>
                <th scope="col">Kind</th>
                <th scope="col">Change</th>
                <th scope="col" className="num">
                  Lines
                </th>
              </tr>
            </thead>
            <tbody>
              {analysis.files.map((f) => (
                <tr key={f.path}>
                  <td className="mono analysis-path">
                    {f.path}
                    {f.previous_path ? <div className="cell-sub">from {f.previous_path}</div> : null}
                  </td>
                  <td className="nowrap">{kindLabels[f.kind]}</td>
                  <td className="nowrap">{f.status[0].toUpperCase() + f.status.slice(1)}</td>
                  <td className="num nowrap">
                    <span className="diff-add">+{f.additions}</span> <span className="diff-del">−{f.deletions}</span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>
    </>
  );
}

const toolLabels: Record<string, string> = {
  build: "Build",
  unit_tests: "Unit tests",
  dependency_scan: "Dependency scan",
  integration_tests: "Integration tests",
  migration_compatibility: "Migration compatibility",
  deploy_preview: "Deploy preview",
  preview_health: "Preview health",
};

function originLabel(origin: CompiledPlan["nodes"][number]["origin"]) {
  switch (origin.kind) {
    case "required":
      return { text: "Required", variant: "neutral" as const };
    case "condition":
      return { text: conditionLabels[origin.condition] ?? origin.condition, variant: "accent" as const };
    case "prerequisite":
      return { text: "Prerequisite", variant: "outline" as const };
    default:
      return { text: "Planner's choice", variant: "outline" as const };
  }
}

/** The execution graph (FR-06): stages by dependency depth, then each node. */
function PlanView({ plan }: { plan: CompiledPlan }) {
  const depth = new Map<string, number>();
  for (const node of plan.nodes) {
    depth.set(node.id, node.depends_on.reduce((d, dep) => Math.max(d, (depth.get(dep) ?? 0) + 1), 0));
  }
  const stages: CompiledPlan["nodes"][] = [];
  for (const node of plan.nodes) (stages[depth.get(node.id) ?? 0] ??= []).push(node);
  const planner = plan.planner === "policy" ? "the policy alone" : plan.planner;

  return (
    <Card title={`Plan · revision ${plan.revision}`}>
      <div className="plan">
        <p className="plan-summary">{plan.summary}</p>
        <p className="muted plan-meta">
          Planned by {planner}
          {plan.policy_version ? ` under policy version ${plan.policy_version}` : ""} · about {plan.estimated_minutes} min
        </p>
        <ol className="plan-stages" aria-label="Execution graph">
          {stages.map((stage, i) => (
            <li key={i} className="plan-stage">
              <span className="plan-stage-label">Stage {i + 1}</span>
              <ul className="plan-nodes">
                {stage.map((node) => {
                  const origin = originLabel(node.origin);
                  return (
                    <li key={node.id} className="plan-node">
                      <div className="plan-node-head">
                        <span className="plan-node-name">{toolLabels[node.id] ?? node.id}</span>
                        <Badge variant={origin.variant}>{origin.text}</Badge>
                      </div>
                      <p className="plan-node-reason">{sentence(node.reason)}</p>
                      {node.depends_on.length > 0 && (
                        <p className="plan-node-deps">After {node.depends_on.map((d) => toolLabels[d] ?? d).join(", ")}</p>
                      )}
                    </li>
                  );
                })}
              </ul>
            </li>
          ))}
        </ol>
        {plan.corrections.length > 0 && (
          <Notice compact tone="warning" title="The compiler changed the proposal">
            <ul>
              {plan.corrections.map((c) => (
                <li key={c}>{c}</li>
              ))}
            </ul>
          </Notice>
        )}
      </div>
    </Card>
  );
}

/** The compiler's own phrases start lowercase; a model's reason is shown as written. */
function sentence(reason: string) {
  return /^(the|another|chosen) /.test(reason) ? reason[0].toUpperCase() + reason.slice(1) : reason;
}
