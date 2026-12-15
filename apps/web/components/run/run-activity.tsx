import Link from "next/link";
import type { LiveRun, RunEvent } from "@/lib/api";
import { routes } from "@/lib/routes";
import { conditionLabels, failureLabels, toolLabels } from "@/lib/run-format";
import type { Tone } from "@/lib/status";
import { triggerLabel } from "./live-runs";

const tool = (id: string) => toolLabels[id] ?? id;
const list = (ids: string[]) => ids.map(tool).join(", ");
const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

const time = (seconds: number) =>
  new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit", second: "2-digit" }).format(
    new Date(seconds * 1000),
  );

/** One event as a sentence, a tone for its marker, and any detail line. */
function describe(e: RunEvent, repository: string): { text: React.ReactNode; tone: Tone; detail?: string } {
  const run = (id: number | null) =>
    id ? (
      <a className="text-link" href={`https://github.com/${repository}/actions/runs/${id}`} target="_blank" rel="noreferrer">
        run {id}
      </a>
    ) : null;
  switch (e.kind) {
    case "started":
      return { text: <>Run started: {triggerLabel(e.trigger).toLowerCase()} at <span className="mono">{e.head_sha.slice(0, 7)}</span></>, tone: "neutral" };
    case "analyzed":
      return {
        text: `Analyzed ${plural(e.files, "changed file", "changed files")}`,
        tone: "neutral",
        detail: e.conditions.length ? `Found: ${e.conditions.map((c) => conditionLabels[c] ?? c).join(", ")}` : "No policy conditions found",
      };
    case "analysis_failed":
      return { text: "Change analysis failed", tone: "danger", detail: e.reason };
    case "planned":
      return {
        text: `Planned ${plural(e.checks.length, "check", "checks")} under ${e.policy_version ? `policy v${e.policy_version}` : "the recommended policy"}`,
        tone: "neutral",
        detail: `${list(e.checks)} · ${e.planner === "policy" ? "policy only" : e.planner}${e.corrections ? ` · ${plural(e.corrections, "correction", "corrections")}` : ""}`,
      };
    case "plan_revised":
      return { text: `Plan revision ${e.revision}: added ${list(e.added)} after ${tool(e.from)}`, tone: "progress", detail: e.reason };
    case "revision_refused":
      return { text: `A needed plan change was refused after ${tool(e.from)}`, tone: "danger", detail: e.reason };
    case "dispatched":
      return { text: <>Started {tool(e.node)}{e.attempt > 1 ? ` (attempt ${e.attempt})` : ""} {run(e.workflow_run_id)}</>, tone: "neutral" };
    case "dispatch_failed":
      return { text: `GitHub didn't start ${tool(e.node)}`, tone: "danger", detail: e.reason };
    case "result": {
      const passed = e.status === "succeeded";
      const verb = passed ? "passed" : e.status === "inconclusive" ? "didn't count" : "failed";
      return {
        text: <>{tool(e.node)} {verb}{e.attempt > 1 ? ` (attempt ${e.attempt})` : ""} {run(e.workflow_run_id)}</>,
        tone: passed ? "success" : "danger",
        detail: e.class ? `${failureLabels[e.class]}${e.step ? `: “${e.step}”` : ""}` : undefined,
      };
    }
    case "retry_requested":
      return { text: `Retry of ${tool(e.node)} requested${e.actor ? "" : " by the policy"} (attempt ${e.attempt})`, tone: "progress" };
    case "gate_evaluated":
      return e.ready
        ? { text: "Release gate satisfied", tone: "success" }
        : { text: `Release gate blocked: ${plural(e.blockers, "problem", "problems")}`, tone: "danger" };
    case "decided":
      return {
        text: e.approved ? "Approved: release-ready" : "Rejected",
        tone: e.approved ? "success" : "danger",
        detail: e.manifest_digest ? `Manifest ${e.manifest_digest}` : undefined,
      };
    case "refused":
      return { text: `Refused: ${e.action}`, tone: "danger", detail: e.reason };
    case "superseded":
      return { text: <>Superseded by <Link className="text-link" href={routes.run(e.by_run)}>a newer commit&apos;s run</Link></>, tone: "neutral" };
  }
}

/** The run's audit history (FR-15), oldest first: what happened, who asked, what was refused. */
export function RunActivity({ run }: { run: LiveRun }) {
  const events = run.events ?? [];
  if (events.length === 0) return null;
  return (
    <section className="card" aria-labelledby="run-activity-title">
      <header className="card-header">
        <h2 className="card-title" id="run-activity-title">
          Activity
        </h2>
        <span className="muted card-header-meta">{plural(events.length, "event", "events")}</span>
      </header>
      <ol className="activity">
        {events.map((e, i) => {
          const { text, tone, detail } = describe(e, run.repository);
          return (
            <li key={`${e.at}-${i}`} className="activity-item">
              <span className={`activity-dot tone-${tone}`} aria-hidden="true" />
              <div className="activity-main">
                <p className="activity-text">{text}</p>
                {detail ? <p className="activity-detail">{detail}</p> : null}
              </div>
              <div className="activity-meta">
                <span>{e.actor ?? "Stackspan"}</span>
                <time dateTime={new Date(e.at * 1000).toISOString()}>{time(e.at)}</time>
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
