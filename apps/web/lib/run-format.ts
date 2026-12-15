import type { Job, LiveRun } from "./api";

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
      return `${checks(total)} planned · about ${run.plan?.estimated_minutes ?? 0} min`;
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
    case "superseded":
      return "Replaced by a newer commit";
  }
}

function blockerCount(run: LiveRun) {
  const gate = run.gate;
  const n = gate ? gate.blockers.length + gate.checks.filter((c) => c.blocker).length : 0;
  return n === 1 ? "1 problem" : `${n} problems`;
}
