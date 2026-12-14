import type { Job, LiveRun } from "./api";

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
    case "superseded":
      return "Replaced by a newer commit";
  }
}
