"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { api, type ChangeAnalysis, type CompiledPlan, type Job, type LiveRun, type Revision } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { IconBranch, IconCommit, IconExternal } from "../icons";
import { Card } from "../ui/card";
import { Disclosure } from "../ui/disclosure";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Badge, Status } from "../ui/status";
import type { Tone } from "@/lib/status";
import { toast } from "../ui/toast";
import { runState, triggerLabel } from "./live-runs";
import { ReleaseGate } from "./release-gate";
import { RunActivity } from "./run-activity";
import { useRunMode } from "./run-mode";
import { conditionLabels, failureAdvice, failureLabels, latestJobs, retryableByHand, runProgress, toolLabels } from "@/lib/run-format";

const kindLabels: Record<ChangeAnalysis["files"][number]["kind"], string> = {
  migration: "Migration",
  dependency: "Dependency",
  workflow: "Workflow",
  test: "Test",
  docs: "Docs",
  source: "Source",
};

/** One run from a pull request event (PRD §6.3), with its change analysis. */
export type RunTab = "overview" | "changes" | "activity";

export function LiveRunDetail({ runId, tab = "overview" }: { runId: string; tab?: RunTab }) {
  const [state, reload] = useRepository((session) => api.run(session.repository_id, runId));
  const [updated, setUpdated] = useState<LiveRun | null>(null);
  const current = state.kind === "ready" ? (updated?.id === runId ? updated : state.data.run) : null;
  const settling = current?.status === "dispatching" || current?.status === "analyzed";
  const repositoryId = state.kind === "ready" ? state.session.repository_id : null;

  // Planning (with a model) and dispatch finish after the webhook replies:
  // check back quietly until the run settles. Every 2 seconds for a minute,
  // then every 30 until a stalled dispatch would show (about 6 minutes).
  useEffect(() => {
    if (!settling || repositoryId === null) return;
    let tries = 0;
    let stopped = false;
    const timer = setInterval(async () => {
      if (++tries > 200) clearInterval(timer);
      if (tries > 30 && tries % 15 !== 0) return;
      const result = await api.run(repositoryId, runId);
      if (!stopped && result.ok) setUpdated(result.data.run);
    }, 2000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [settling, repositoryId, runId]);

  // While checks run, ask the API to read finished results from GitHub. The
  // workflow_run webhook usually gets there first; this covers a missed one.
  // Only while the tab is visible, for at most 30 minutes.
  const executing = current?.status === "executing";
  useEffect(() => {
    if (!executing || repositoryId === null) return;
    let tries = 0;
    let stopped = false;
    const timer = setInterval(async () => {
      if (document.hidden) return;
      if (++tries > 180) clearInterval(timer);
      const result = await api.collectRun(repositoryId, runId);
      if (!stopped && result.ok) setUpdated(result.data.run);
    }, 10000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [executing, repositoryId, runId]);

  // A run waiting for a concurrency slot starts when another run finishes:
  // check every 15 seconds while the tab is visible, for up to an hour.
  const waiting = current?.status === "planned" && !!current.waiting;
  useEffect(() => {
    if (!waiting || repositoryId === null) return;
    let tries = 0;
    let stopped = false;
    const timer = setInterval(async () => {
      if (document.hidden) return;
      if (++tries > 240) clearInterval(timer);
      const result = await api.run(repositoryId, runId);
      if (!stopped && result.ok) setUpdated(result.data.run);
    }, 15000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [waiting, repositoryId, runId]);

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
            There&apos;s no run with this id in the connected repository. If it belongs to another one,{" "}
            <Link className="text-link" href={routes.connectRepository}>
              switch repository
            </Link>{" "}
            and open the link again.
          </Notice>
        ) : (
          <LoadError title="Couldn't load the run" message={state.message} onRetry={reload} />
        )}
      </>
    );
  }

  const run = current ?? state.data.run;
  const pullUrl = `https://github.com/${run.repository}/pull/${run.number}`;

  return (
    <>
      <PageHeader
        title={run.title}
        description={
          <>
            <span className="run-number">#{run.number}</span> in <span className="mono">{run.repository}</span>
          </>
        }
        actions={
          <a className="button button-secondary" href={pullUrl} target="_blank" rel="noreferrer">
            Open pull request
            <IconExternal size={14} />
          </a>
        }
      />

      <RunNotice run={run} repositoryId={state.session.repository_id} onUpdated={setUpdated} />

      <RunSections run={run} tab={tab} repositoryId={state.session.repository_id} onUpdated={setUpdated} />
    </>
  );
}

/** The run's tabs and the selected tab's sections. Shared with the public demo. */
export function RunSections({
  run,
  tab,
  repositoryId,
  onUpdated,
}: {
  run: LiveRun;
  tab: RunTab;
  repositoryId: number;
  onUpdated: (run: LiveRun) => void;
}) {
  const pullUrl = `https://github.com/${run.repository}/pull/${run.number}`;
  return (
    <>
      <RunTabs run={run} tab={tab} />

      {tab === "overview" ? (
        <>
          <RunSummary run={run} pullUrl={pullUrl} />
          <ReleaseGate run={run} repositoryId={repositoryId} onUpdated={onUpdated} />
          {run.plan && <PlanView plan={run.plan} jobs={run.jobs ?? []} runStatus={run.status} revisions={run.revisions ?? []} />}
        </>
      ) : null}

      {tab === "changes" ? (
        run.analysis ? (
          <AnalysisView analysis={run.analysis} repository={run.repository} sha={run.head_sha} baseRef={run.base_ref} />
        ) : (
          <Notice tone="info" title="No change analysis yet">
            {run.analysis_error ?? "The changes are read before the plan is made."}
          </Notice>
        )
      ) : null}

      {tab === "activity" ? <RunActivity run={run} /> : null}
    </>
  );
}

/**
 * One page per kind of detail, like Vercel's deployment tabs and GitLab's
 * merge request tabs, so the run's facts, its changes and its full history
 * don't stack into one long scroll. Links, so each tab has its own address.
 */
function RunTabs({ run, tab }: { run: LiveRun; tab: RunTab }) {
  const { href, tabBase } = useRunMode();
  const base = tabBase ?? href(run.id);
  const tabs: { key: RunTab; label: string; count?: number }[] = [
    { key: "overview", label: "Overview" },
    { key: "changes", label: "Changes", count: run.analysis?.total_files },
    { key: "activity", label: "Activity", count: run.events?.length },
  ];
  return (
    <nav className="run-tabs" aria-label="Run">
      {tabs.map((t) => (
        <Link
          key={t.key}
          href={t.key === "overview" ? base : `${base}?tab=${t.key}`}
          aria-current={tab === t.key ? "page" : undefined}
          scroll={false}
        >
          {t.label}
          {t.count !== undefined ? (
            <span className="count">{t.count}</span>
          ) : null}
        </Link>
      ))}
    </nav>
  );
}

const dateTime = (seconds: number) =>
  new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(new Date(seconds * 1000));

/** The run at a glance, in the shape of Vercel's deployment details: facts, then where the code came from. */
function RunSummary({ run, pullUrl }: { run: LiveRun; pullUrl: string }) {
  const status = runState[run.status];
  const commitUrl = `https://github.com/${run.repository}/commit/${run.head_sha}`;
  const plan = run.plan;
  return (
    <section className="card run-summary" aria-label="Run summary">
      <dl className="run-facts">
        <div className="run-fact">
          <dt>Status</dt>
          <dd>
            <Status tone={status.tone} label={status.label} />
            <span className="run-fact-sub">{runProgress(run)}</span>
          </dd>
        </div>
        <div className="run-fact">
          <dt>Started</dt>
          <dd>
            <time dateTime={new Date(run.created_at * 1000).toISOString()}>{dateTime(run.created_at)}</time>
            <span className="run-fact-sub">
              {triggerLabel(run.trigger)} by {run.sender}
            </span>
          </dd>
        </div>
        <div className="run-fact">
          <dt>Plan</dt>
          <dd>
            {plan ? (
              <>
                Revision {plan.revision}
                <span className="run-fact-sub">
                  {plan.policy_version ? `Policy v${plan.policy_version} · ` : ""}about {plan.estimated_minutes} min
                </span>
              </>
            ) : (
              <span className="muted">Not planned yet</span>
            )}
          </dd>
        </div>
        <div className="run-fact">
          <dt>Tests</dt>
          <dd>
            <span>
              Commit <span className="mono">{run.head_sha.slice(0, 7)}</span>
            </span>
            <span className="run-fact-sub">
              {run.base_ref ? (
                <>
                  With the workflow files on <span className="mono">{run.base_ref}</span>, so the pull request can&apos;t change its own checks
                </>
              ) : (
                "With the workflow files on the default branch, so the pull request can't change its own checks"
              )}
            </span>
          </dd>
        </div>
        <div className="run-fact run-fact-wide">
          <dt>Source</dt>
          <dd className="run-source">
            <span className="run-source-item">
              <IconBranch size={14} aria-hidden="true" />
              <span className="mono">{run.head_ref}</span>
            </span>
            <a className="run-source-item text-link" href={commitUrl} target="_blank" rel="noreferrer">
              <IconCommit size={14} aria-hidden="true" />
              <span className="mono">{run.head_sha.slice(0, 7)}</span>
            </a>
            <a className="run-source-item text-link" href={pullUrl} target="_blank" rel="noreferrer">
              Pull request #{run.number}
            </a>
            <span className="run-source-item muted">
              Run <span className="mono">{run.id}</span>
            </span>
          </dd>
        </div>
      </dl>
    </section>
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

  async function retry(nodeId: string) {
    if (working) return;
    setWorking(true);
    const result = await api.retryCheck(repositoryId, run.id, nodeId);
    setWorking(false);
    if (!result.ok) {
      setFailure(result.data.message);
      return;
    }
    setFailure(null);
    onUpdated(result.data.run);
    toast(`Retrying ${toolLabels[nodeId] ?? nodeId}`);
  }

  async function dispatch() {
    if (working) return;
    setWorking(true);
    const result = await api.dispatchRun(repositoryId, run.id);
    setWorking(false);
    if (!result.ok) {
      setFailure(result.data.message);
      return;
    }
    setFailure(null);
    onUpdated(result.data.run);
    if (result.data.run.status === "executing") toast("Checks dispatched to GitHub Actions");
    else if (result.data.run.waiting) toast("Still waiting for a free slot");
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
        {failure ?? run.analysis_error ?? "Stackspan reads the pull request's changed files and matches them to the release policy's conditions."}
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
  if (run.status === "dispatching") {
    if (dispatchStalled(run)) {
      return (
        <Notice
          tone="warning"
          role={failure ? "alert" : undefined}
          title="Dispatch didn't finish"
          actions={
            <button type="button" className="button button-secondary" onClick={dispatch} aria-disabled={working || undefined}>
              {working ? <span className="button-spinner" aria-hidden="true" /> : null}
              {working ? "Resuming…" : "Resume dispatch"}
            </button>
          }
        >
          {failure ??
            "Starting this run's checks stopped partway. Resuming asks GitHub which checks already started, records those, and starts only the rest."}
        </Notice>
      );
    }
    return (
      <Notice tone="info" title="Dispatching checks">
        Stackspan is starting the plan&apos;s checks in GitHub Actions.
      </Notice>
    );
  }
  if (run.status === "executing") {
    const running = [...latestJobs(run.jobs).values()].filter((j) => j.status === "dispatched").length;
    if (run.collect_error) {
      return (
        <Notice tone="warning" title="Couldn't read results from GitHub">
          {run.collect_error}
        </Notice>
      );
    }
    // Running retries: the attempt before each running one asked for it.
    const retries = [...latestJobs(run.jobs).values()]
      .filter((j) => j.status === "dispatched" && j.attempt > 1)
      .map((j) => run.jobs.find((p) => p.node_id === j.node_id && p.attempt === j.attempt - 1))
      .filter((p): p is Job => !!p?.failure?.retry);
    return (
      <Notice tone="info" title="Checks are running in GitHub Actions">
        {retries.map((p) => (
          <p key={p.node_id}>
            Retrying {toolLabels[p.node_id] ?? p.node_id}{" "}
            {p.failure?.retried_by
              ? `as ${p.failure.retried_by} asked`
              : `after ${p.failure?.class === "infrastructure" ? "an infrastructure failure" : "a failure"}, as the policy allows`}
            .
          </p>
        ))}
        {running === 1 ? "1 workflow is" : `${running} workflows are`} checking commit{" "}
        <span className="mono">{run.head_sha.slice(0, 7)}</span>. Results are read from GitHub as each one finishes, and the checks that wait on them start then.
      </Notice>
    );
  }
  if (run.status === "checks_passed" || run.status === "awaiting_approval") {
    return (
      <Notice tone="info" title="Waiting for a maintainer's decision">
        Every check the policy requires passed, by GitHub&apos;s own record of each workflow run Stackspan started. Approve or reject it under
        Release gate.
      </Notice>
    );
  }
  if (run.status === "blocked") {
    return (
      <Notice tone="danger" title="The release gate is blocking this run">
        Every planned check passed, but the policy requires more than they cover. The problems are listed under Release gate. Push a fix
        to start a new run, or reject this one.
      </Notice>
    );
  }
  if (run.status === "release_ready") {
    return (
      <Notice tone="success" title="Release-ready">
        Approved by {run.decision?.by ?? "a maintainer"}. The decision and its evidence manifest are bound to commit{" "}
        <span className="mono">{run.head_sha.slice(0, 7)}</span>; a new push replaces them. Nothing was deployed to production.
      </Notice>
    );
  }
  if (run.status === "rejected") {
    return (
      <Notice tone="warning" title={`Rejected by ${run.decision?.by ?? "a maintainer"}`}>
        This commit won&apos;t be released. Push a new commit to start a new run.
      </Notice>
    );
  }
  if (run.status === "limit_reached") {
    const hit = run.limit;
    return (
      <Notice
        tone="danger"
        title={hit?.kind === "execution_time" ? `Stopped at its ${hit.limit}-minute time limit` : "Stopped: today's check budget is used up"}
      >
        {hit?.message ?? "An operational limit stopped this run. Push again to start a new run."}
      </Notice>
    );
  }
  if (run.status === "checks_failed") {
    const stopped = [...latestJobs(run.jobs).values()].filter((j) => j.status === "failed" || j.status === "inconclusive");
    const refused = (run.revisions ?? []).filter((r) => r.added.length === 0);
    if (stopped.length === 0 && refused.length > 0) {
      return (
        <Notice tone="danger" title="The plan needed a change the policy doesn't allow">
          {refused[refused.length - 1].reason} Every check that ran passed, but this run can&apos;t approve a release. Raise the
          policy&apos;s plan revision or time limit, then push again.
        </Notice>
      );
    }
    const retryable = stopped.filter(retryableByHand);
    return (
      <Notice
        tone="danger"
        role={failure ? "alert" : undefined}
        title={stopped.length === 1 ? "A check didn't pass" : `${stopped.length} checks didn't pass`}
      >
        <ul className="stopped-checks">
          {stopped.map((j) => (
            <li key={j.node_id}>
              <div className="stopped-check-head">
                <strong>{toolLabels[j.node_id] ?? j.node_id}</strong>
                {j.failure ? <Badge variant="outline">{failureLabels[j.failure.class] ?? "Failed"}</Badge> : null}
                {retryableByHand(j) ? (
                  <button
                    type="button"
                    className="button button-secondary button-sm"
                    onClick={() => retry(j.node_id)}
                    aria-disabled={working || undefined}
                  >
                    Retry {toolLabels[j.node_id] ?? j.node_id}
                  </button>
                ) : null}
              </div>
              <span>{failureAdvice(j) ?? j.error ?? "It didn't pass."}</span>
              {j.failure?.class === "integrity" && j.error ? <span className="muted">{j.error}</span> : null}
            </li>
          ))}
        </ul>
        {failure ? <p className="field-error">{failure}</p> : null}
        Checks that wait on {stopped.length === 1 ? "it" : "them"} didn&apos;t run.
        {retryable.length === stopped.length ? " Retrying runs them afterwards." : retryable.length > 0 ? " Retry what can be retried, or push a fix to start a new run." : " Push a fix to start a new run."}
      </Notice>
    );
  }
  if (run.status === "planned" && run.waiting) {
    return (
      <Notice
        tone="info"
        title="Waiting for a free slot"
        actions={
          <button type="button" className="button" onClick={dispatch} aria-disabled={working || undefined}>
            {working ? <span className="button-spinner" aria-hidden="true" /> : null}
            {working ? "Checking…" : "Try now"}
          </button>
        }
      >
        {failure ?? run.waiting.reason} Nothing has started in GitHub Actions yet.
      </Notice>
    );
  }
  const failed = run.status === "dispatch_failed";
  return (
    <Notice
      tone={failed ? "danger" : "info"}
      role={failure ? "alert" : undefined}
      title={failed ? "GitHub didn't start the checks" : "Ready to dispatch"}
      actions={
        <button type="button" className="button button-primary" onClick={dispatch} aria-disabled={working || undefined}>
          {working ? <span className="button-spinner" aria-hidden="true" /> : null}
          {working ? "Dispatching…" : failed ? "Dispatch again" : "Dispatch"}
        </button>
      }
    >
      {failure ?? run.dispatch_error ?? "The plan is validated. Dispatching starts its first checks as GitHub Actions workflows on the default branch."}
    </Notice>
  );
}

/** `dispatcher::CLAIM_LEASE_SECONDS`: a dispatch older than this has stopped. */
const DISPATCH_LEASE_SECONDS = 300;

function dispatchStalled(run: LiveRun) {
  const at = run.dispatch_claim?.at;
  return at === undefined || Date.now() / 1000 - at >= DISPATCH_LEASE_SECONDS;
}

const jobStates: Record<Job["status"], { label: string; tone: Tone }> = {
  dispatched: { label: "Running", tone: "progress" },
  dispatch_failed: { label: "Not started", tone: "danger" },
  succeeded: { label: "Passed", tone: "success" },
  failed: { label: "Failed", tone: "danger" },
  inconclusive: { label: "Doesn't count", tone: "danger" },
};


function AnalysisView({
  analysis,
  repository,
  sha,
  baseRef,
}: {
  analysis: ChangeAnalysis;
  repository: string;
  sha: string;
  baseRef: string;
}) {
  const fileUrl = (path: string) => `https://github.com/${repository}/blob/${sha}/${path.split("/").map(encodeURIComponent).join("/")}`;
  const read = analysis.files.length;
  const conditions = analysis.conditions.length;
  const push = analysis.push ?? null;
  // Only a complete list can say a file has no net change.
  const inPullRequest = read >= analysis.total_files ? new Set(analysis.files.map((f) => f.path)) : null;
  const statusLabel = (status: string) => status[0].toUpperCase() + status.slice(1);

  return (
    <section className="card" aria-labelledby="run-changes-title">
      <header className="card-header">
        <h2 className="card-title" id="run-changes-title">
          Changes
        </h2>
      </header>
      <div className="disclosures">
        <Disclosure
          title="Change analysis"
          open={conditions > 0 || analysis.uncertainty.length > 0}
          meta={conditions === 0 ? "No conditions" : conditions === 1 ? "1 condition" : `${conditions} conditions`}
        >
          <div className="analysis">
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
        </Disclosure>

        {push && (
          <Disclosure
            title="Changed in this push"
            meta={
              <>
                <span className="mono">{push.before_sha.slice(0, 7)}</span> → <span className="mono">{sha.slice(0, 7)}</span> ·{" "}
                {push.total_files} {push.total_files === 1 ? "file" : "files"}
              </>
            }
          >
            <p className="muted analysis-totals">
              {push.rewrote_history
                ? "This push rewrote history, so this compares from where the old and new commits last shared history. "
                : null}
              For reading only. The policy matches the whole pull request, so a change a later push undoes stops counting.
            </p>
            {push.files.length === 0 ? (
              <p className="muted">This push changed no files.</p>
            ) : (
              <div className="table-scroll" role="region" aria-label="Changed in this push" tabIndex={0}>
                <table className="table">
                  <thead>
                    <tr>
                      <th scope="col">File</th>
                      <th scope="col">Change</th>
                      <th scope="col" className="num">
                        Lines
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {push.files.map((f) => (
                      <tr key={f.path}>
                        <td className="mono analysis-path">
                          {f.path}
                          {f.previous_path ? <div className="cell-sub">from {f.previous_path}</div> : null}
                          {inPullRequest && !inPullRequest.has(f.path) ? (
                            <div className="cell-sub analysis-path-note">Same as {baseRef || "the base branch"}: no change in the pull request overall</div>
                          ) : null}
                        </td>
                        <td className="nowrap">{statusLabel(f.status)}</td>
                        <td className="num nowrap">
                          <span className="diff-add">+{f.additions}</span> <span className="diff-del">−{f.deletions}</span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Disclosure>
        )}

        <Disclosure
          title="Changed in the pull request"
          meta={
            <>
              {analysis.total_files} {analysis.total_files === 1 ? "file" : "files"} · <span className="diff-add">+{analysis.additions}</span>{" "}
              <span className="diff-del">−{analysis.deletions}</span>
            </>
          }
        >
          <p className="muted analysis-totals">
            Every commit on the pull request together, compared with {baseRef || "the base branch"}, as in GitHub&apos;s Files changed tab. The
            policy matches these files.
            {read < analysis.total_files ? ` Showing the ${read} files GitHub returned of ${analysis.total_files}.` : null}
          </p>
          <div className="table-scroll" role="region" aria-label="Changed in the pull request" tabIndex={0}>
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
                    <td className="nowrap">{statusLabel(f.status)}</td>
                    <td className="num nowrap">
                      <span className="diff-add">+{f.additions}</span> <span className="diff-del">−{f.deletions}</span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Disclosure>
      </div>
    </section>
  );
}

function originLabel(origin: CompiledPlan["nodes"][number]["origin"]) {
  switch (origin.kind) {
    case "required":
      return { text: "Required", variant: "neutral" as const };
    case "condition":
      return { text: conditionLabels[origin.condition] ?? origin.condition, variant: "accent" as const };
    case "prerequisite":
      return { text: "Prerequisite", variant: "outline" as const };
    case "evidence":
      return { text: `Added after ${toolLabels[origin.from] ?? origin.from}`, variant: "accent" as const };
    default:
      return { text: "Planner's choice", variant: "outline" as const };
  }
}

/** The execution graph (FR-06): stages by dependency depth, then each node. */
function PlanView({
  plan,
  jobs,
  runStatus,
  revisions,
}: {
  plan: CompiledPlan;
  jobs: Job[];
  runStatus: LiveRun["status"];
  revisions: Revision[];
}) {
  const latest = latestJobs(jobs);
  // Before dispatch a node has no job and needs no label.
  const unstarted =
    runStatus === "executing" || runStatus === "dispatching"
      ? { label: "Waiting", tone: "pending" as Tone }
      : runStatus === "checks_failed"
        ? { label: "Not run", tone: "neutral" as Tone }
        : null;
  const depth = new Map<string, number>();
  for (const node of plan.nodes) {
    depth.set(node.id, node.depends_on.reduce((d, dep) => Math.max(d, (depth.get(dep) ?? 0) + 1), 0));
  }
  const stages: CompiledPlan["nodes"][] = [];
  for (const node of plan.nodes) (stages[depth.get(node.id) ?? 0] ??= []).push(node);
  const planner = plan.planner === "policy" ? "the policy alone" : plan.planner;
  const total = plan.nodes.length;

  return (
    <Card title="Checks" actions={<span className="muted card-meta">{total === 1 ? "1 check" : `${total} checks`} · revision {plan.revision}</span>}>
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
                  const job = latest.get(node.id);
                  const jobState = job ? jobStates[job.status] : null;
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
                      {job && jobState ? (
                        <div className="plan-node-job">
                          <Status tone={jobState.tone} label={jobState.label} />
                          {job.attempt > 1 ? <span className="muted">Attempt {job.attempt}</span> : null}
                          {job.html_url ? (
                            <a className="text-link" href={job.html_url} target="_blank" rel="noreferrer">
                              Workflow run
                            </a>
                          ) : (
                            <span className="mono muted">{job.workflow}</span>
                          )}
                        </div>
                      ) : unstarted ? (
                        <div className="plan-node-job">
                          <Status tone={unstarted.tone} label={unstarted.label} />
                        </div>
                      ) : null}
                      {job?.error && job.status !== "succeeded" ? <p className="plan-node-error">{job.error}</p> : null}
                      {job?.failure && job.status !== "dispatched" ? (
                        <p className="plan-node-failure">
                          <Badge variant="outline">{failureLabels[job.failure.class] ?? "Failed"}</Badge> {failureAdvice(job)}
                        </p>
                      ) : null}
                      {job?.evidence ? <EvidenceLine job={job} /> : null}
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
        {revisions.length > 0 && <RevisionHistory revisions={revisions} />}
      </div>
    </Card>
  );
}

/** FR-09: each change to the plan, the result it came from, and any the policy refused. */
function RevisionHistory({ revisions }: { revisions: Revision[] }) {
  return (
    <section className="plan-changes" aria-labelledby="plan-changes-title">
      <h3 className="plan-changes-title" id="plan-changes-title">
        Plan changes
      </h3>
      <p className="muted plan-changes-note">
        A check&apos;s result can add checks to the plan. It can never pass or remove one.
      </p>
      <ol className="plan-change-list">
        {revisions.map((r) => {
          const refused = r.added.length === 0;
          const from = toolLabels[r.evidence_node] ?? r.evidence_node;
          return (
            <li key={`${r.revision}-${r.at}`} className="plan-change" data-refused={refused || undefined}>
              <div className="plan-change-head">
                {refused ? (
                  <Status tone="danger" label="Change refused" />
                ) : (
                  <span className="plan-change-name">
                    Revision {r.revision}: added {r.added.map((id) => toolLabels[id] ?? id).join(", ")}
                  </span>
                )}
                <time className="muted" dateTime={new Date(r.at * 1000).toISOString()}>
                  {dateTime(r.at)}
                </time>
              </div>
              <p className="plan-change-reason">{r.reason}</p>
              <p className="muted plan-change-source">
                From {from}
                {r.evidence_attempt > 1 ? `, attempt ${r.evidence_attempt}` : ""}
                {r.workflow_run_id ? (
                  <>
                    {" · workflow run "}
                    <span className="mono">{r.workflow_run_id}</span>
                  </>
                ) : null}
              </p>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

/** What a result rests on: the artifact GitHub hashed, and the workflow revision. */
function EvidenceLine({ job }: { job: Job }) {
  const evidence = job.evidence!;
  const artifact = evidence.artifacts.find((a) => a.name.startsWith("build-") && a.digest);
  return (
    <p className="plan-node-evidence">
      {artifact ? (
        <>
          Artifact <span className="mono" title={artifact.digest ?? undefined}>{artifact.digest!.slice(0, 19)}…</span> ·{" "}
        </>
      ) : null}
      Workflow at <span className="mono">{evidence.workflow_sha.slice(0, 7)}</span>
      {evidence.dropped_columns?.length ? (
        <>
          <br />
          Drops {evidence.dropped_columns.map((c, i) => (
            <span key={c}>
              {i > 0 ? ", " : ""}
              <span className="mono">{c}</span>
            </span>
          ))}
        </>
      ) : null}
    </p>
  );
}

/** The compiler's own phrases start lowercase; a model's reason is shown as written. */
function sentence(reason: string) {
  return /^(the|another|chosen) /.test(reason) ? reason[0].toUpperCase() + reason.slice(1) : reason;
}
