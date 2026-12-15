"use client";

import Link from "next/link";
import { Fragment, useMemo, useState } from "react";
import type { LiveRun, RunEvent } from "@/lib/api";
import { routes } from "@/lib/routes";
import { conditionLabels, failureLabels, toolLabels } from "@/lib/run-format";
import type { Tone } from "@/lib/status";
import { IconCheck, IconClock, IconRefresh, IconSearch, IconX } from "../icons";
import { triggerLabel } from "./live-runs";
import { useRunMode } from "./run-mode";

const tool = (id: string) => toolLabels[id] ?? id;
const list = (ids: string[]) => ids.map(tool).join(", ");
const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

const time = (seconds: number) =>
  new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit", second: "2-digit" }).format(
    new Date(seconds * 1000),
  );

/** One event as a sentence, a tone for its marker, and any detail line. */
function describe(
  e: RunEvent,
  repository: string,
  runHref: (id: string) => string = routes.run,
): { text: React.ReactNode; tone: Tone; detail?: string } {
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
        detail: e.class ? `${failureLabels[e.class] ?? "Failed"}${e.step ? `: “${e.step}”` : ""}` : undefined,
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
    case "manifest_archived":
      return { text: "Manifest stored in the evidence bucket", tone: "neutral", detail: `s3://${e.bucket}/${e.key}` };
    case "refused":
      return { text: `Refused: ${e.action}`, tone: "danger", detail: e.reason };
    case "superseded":
      return { text: <>Superseded by <Link className="text-link" href={runHref(e.by_run)}>a newer run</Link></>, tone: "neutral" };
    case "waiting":
      return { text: "Waiting for a free slot", tone: "pending", detail: e.reason };
    case "limit_reached":
      return {
        text: e.limit === "execution_time" ? "Stopped at its time limit" : "Stopped: today's check budget is used up",
        tone: "danger",
        detail: e.reason,
      };
  }
}

type Filter = "all" | "checks" | "people" | "problems";

const filterLabels: Record<Filter, string> = { all: "All", checks: "Checks", people: "People", problems: "Problems" };

const CHECK_KINDS = new Set<RunEvent["kind"]>(["dispatched", "dispatch_failed", "result", "retry_requested"]);

const clock = (seconds: number) =>
  new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }).format(new Date(seconds * 1000));
const day = (seconds: number) => new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" }).format(new Date(seconds * 1000));

/** Words to search an event by: every value it carries, and the checks' names. */
function searchText(e: RunEvent) {
  const values = Object.values(e).flatMap((v) => (Array.isArray(v) ? v : [v]));
  return values
    .filter((v) => v !== null && v !== undefined)
    .map((v) => (typeof v === "string" ? `${v} ${toolLabels[v] ?? ""}` : String(v)))
    .join(" ")
    .toLowerCase();
}

function Glyph({ tone }: { tone: Tone }) {
  if (tone === "success") return <IconCheck size={14} />;
  if (tone === "danger") return <IconX size={14} />;
  if (tone === "progress") return <IconRefresh size={14} />;
  if (tone === "pending") return <IconClock size={14} />;
  return <span className="log-dot" />;
}

/** One row of an activity log: an event, and the run it belongs to when the log spans runs. */
export type LogEntry = { e: RunEvent; repository: string; run?: { id: string; label: string } };

/**
 * The run's audit history (FR-15), read like a deployment log in Vercel or
 * GitLab's system notes: one dense row per event, oldest first, with the time
 * in a fixed column. Filters and search narrow it; problems are tinted.
 */
export function RunActivity({ run }: { run: LiveRun }) {
  const entries = useMemo(() => (run.events ?? []).map((e) => ({ e, repository: run.repository })), [run.events, run.repository]);
  return <ActivityLog entries={entries} empty="Nothing recorded yet. Runs started before the audit history existed have none." />;
}

/** The log itself, for one run or, with `run` on each entry, for many (the audit log). */
export function ActivityLog({
  entries,
  title = "Activity",
  empty,
}: {
  entries: LogEntry[];
  title?: string;
  empty: React.ReactNode;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const { href } = useRunMode();
  const rows = useMemo(
    () =>
      entries.map(({ e, repository, run }, i) => ({
        e,
        i,
        run,
        ...describe(e, repository, href),
        search: `${searchText(e)} ${run?.label.toLowerCase() ?? ""} ${run?.id ?? ""}`,
      })),
    [entries, href],
  );
  const matches = (f: Filter) => (r: (typeof rows)[number]) =>
    f === "all" ||
    (f === "checks" && CHECK_KINDS.has(r.e.kind)) ||
    (f === "people" && r.e.actor !== null) ||
    (f === "problems" && r.tone === "danger");
  const counts = Object.fromEntries((Object.keys(filterLabels) as Filter[]).map((f) => [f, rows.filter(matches(f)).length])) as Record<Filter, number>;
  const needle = query.trim().toLowerCase();
  const shown = rows.filter(matches(filter)).filter((r) => !needle || r.search.includes(needle));
  const titleId = `${title.toLowerCase().replace(/\W+/g, "-")}-title`;

  if (rows.length === 0) {
    return (
      <section className="card" aria-labelledby={titleId}>
        <header className="card-header">
          <h2 className="card-title" id={titleId}>
            {title}
          </h2>
        </header>
        <p className="log-empty muted">{empty}</p>
      </section>
    );
  }

  let lastDay = "";
  return (
    <section className="card log" aria-labelledby={titleId}>
      <header className="card-header log-toolbar">
        <h2 className="card-title" id={titleId}>
          {title}
        </h2>
        <div className="segmented log-filters" role="group" aria-label="Show">
          {(Object.keys(filterLabels) as Filter[]).map((f) => (
            <button key={f} type="button" aria-pressed={filter === f} onClick={() => setFilter(f)}>
              {filterLabels[f]} <span className="count">{counts[f]}</span>
            </button>
          ))}
        </div>
        <label className="log-search">
          <span className="visually-hidden">Find in {title.toLowerCase()}</span>
          <IconSearch size={14} />
          <input className="input" type="search" placeholder={`Find in ${title.toLowerCase()}`} value={query} onChange={(ev) => setQuery(ev.target.value)} />
        </label>
      </header>
      <p className="visually-hidden" role="status">
        {shown.length === rows.length ? "" : `Showing ${shown.length} of ${rows.length} events`}
      </p>
      {shown.length === 0 ? (
        <p className="log-empty muted">No events match.</p>
      ) : (
        <ol className="log-rows">
          {shown.map(({ e, i, run, text, tone, detail }) => {
            const today = day(e.at);
            const separator = today !== lastDay ? today : null;
            lastDay = today;
            return (
              <Fragment key={`${run?.id ?? ""}-${e.at}-${i}`}>
                {separator ? (
                  <li className="log-day" aria-hidden="true">
                    {separator}
                  </li>
                ) : null}
                <li className={`log-row tone-${tone}`}>
                  <time className="log-time" dateTime={new Date(e.at * 1000).toISOString()} title={time(e.at)}>
                    {clock(e.at)}
                  </time>
                  <span className={`log-glyph tone-${tone}`} aria-hidden="true">
                    <Glyph tone={tone} />
                  </span>
                  <div className="log-message">
                    <span className="log-text">{text}</span>
                    {detail ? <span className="log-detail">{detail}</span> : null}
                    {run ? (
                      <Link className="log-run" href={href(run.id)}>
                        {run.label}
                      </Link>
                    ) : null}
                  </div>
                  <span className="log-actor">{e.actor ?? "Stackspan"}</span>
                </li>
              </Fragment>
            );
          })}
        </ol>
      )}
    </section>
  );
}
