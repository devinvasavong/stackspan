import type { Job, JobFailure, LiveRun } from "./api";

export const conditionLabels: Record<string, string> = {
  database_schema_changed: "Database schema changed",
  checkout_api_changed: "Checkout API changed",
  dependency_manifest_changed: "Dependencies changed",
};

/** Catalog tool ids as people read them. */
export const toolLabels: Record<string, string> = {
  build: "Build",
  unit_tests: "Unit tests",
  dependency_scan: "Dependency scan",
  integration_tests: "Integration tests",
  migration_compatibility: "Migration compatibility",
  data_migration_check: "Data migration check",
  deploy_preview: "Deploy preview",
  preview_health: "Preview health",
};

/** The newest attempt for each node. */
export function latestJobs(jobs: Job[]) {
  const latest = new Map<string, Job>();
  for (const job of jobs) {
    const seen = latest.get(job.node_id);
    if (!seen || job.attempt > seen.attempt) latest.set(job.node_id, job);
  }
  return latest;
}

/** One line under a run's status: how far it got, or why it stopped. */
export function runProgress(run: LiveRun): string {
  const total = run.plan?.nodes.length ?? 0;
  const latest = [...latestJobs(run.jobs ?? []).values()];
  const passed = latest.filter((j) => j.status === "succeeded").length;
  const stopped = latest.find((j) => j.status === "failed" || j.status === "inconclusive");
  const checks = (n: number) => `${n} ${n === 1 ? "check" : "checks"}`;
  switch (run.status) {
    case "queued":
      return "Waiting for change analysis";
    case "analyzed":
      return "Planning";
    case "analysis_failed":
      return "Couldn't read the changes";
    case "planned":
      return run.waiting
        ? "Waiting for a free slot"
        : `${checks(total)} planned · about ${run.plan?.estimated_minutes ?? 0} min`;
    case "dispatching":
    case "executing":
      return `${passed} of ${checks(total)} passed`;
    case "dispatch_failed":
      return "GitHub didn't start a check";
    case "checks_passed":
      return `${checks(total)} passed`;
    case "checks_failed":
      return stopped
        ? `${toolLabels[stopped.node_id] ?? stopped.node_id} ${stopped.status === "failed" ? "failed" : "didn't count"}`
        : run.revisions?.some((r) => r.added.length === 0)
          ? "A needed plan change was refused"
          : "A check didn't pass";
    case "awaiting_approval":
      return `${checks(total)} passed · waiting for a maintainer`;
    case "blocked":
      return `Release gate: ${blockerCount(run)} blocking`;
    case "release_ready":
      return `Approved by ${run.decision?.by ?? "a maintainer"}`;
    case "rejected":
      return `Rejected by ${run.decision?.by ?? "a maintainer"}`;
    case "limit_reached":
      return run.limit?.kind === "execution_time"
        ? `Stopped at its ${run.limit.limit}-minute limit`
        : "Stopped: today's check budget is used up";
    case "superseded":
      return "Replaced by a newer commit";
  }
}

function blockerCount(run: LiveRun) {
  const gate = run.gate;
  const n = gate ? gate.blockers.length + gate.checks.filter((c) => c.blocker).length : 0;
  return n === 1 ? "1 problem" : `${n} problems`;
}

/** Short names for failure classes, for badges. */
export const failureLabels: Record<JobFailure["class"], string> = {
  infrastructure: "Infrastructure",
  configuration: "Setup",
  check_failed: "Check failed",
  integrity: "Doesn't count",
};

/** What to do about a job's failure, in one sentence. */
export function failureAdvice(job: Job): string | null {
  const f = job.failure;
  if (!f) return null;
  const at = f.step ? `“${f.step}” failed` : null;
  switch (f.class) {
    case "infrastructure":
      return `${at ? `${at}: ` : ""}a runner, network or GitHub problem, not the code. ${
        f.retry ? "Stackspan is retrying it." : "The policy's automatic retries are used up; retry it once things are healthy."
      }`;
    case "configuration":
      return `${at ? `${at}: ` : ""}the workflow, repository variables or cloud setup need a fix. Fix it, then retry. If the code itself is at fault, push a fix instead.`;
    case "check_failed":
      return `${at ? `${at}: ` : ""}the check found a problem in this commit. Push a fix to start a new run.`;
    case "integrity":
      return "This result isn't the run Stackspan dispatched, so it can't count or be retried. Push again to start a new run.";
  }
}

/** Whether a person may ask for another attempt (`failure::retryable_by_hand`). */
export const retryableByHand = (job: Job) =>
  !!job.failure && !job.failure.retry && (job.failure.class === "infrastructure" || job.failure.class === "configuration") && job.attempt < 10;
