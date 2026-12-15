"use client";

import Link from "next/link";
import { api } from "@/lib/api";
import { routes } from "@/lib/routes";
import { useRepository } from "@/lib/use-repository";
import { Card } from "../ui/card";
import { ConnectFirst, LoadError, TableSkeleton } from "../ui/live-states";
import { UsageList } from "../ui/meter";
import { PageHeader } from "../ui/page-header";

const header = (
  <PageHeader
    title="Usage"
    description="Limits the server enforces for this repository, whatever its policy says. Days are UTC."
  />
);

/** The server's operational limits and today's use (FR-17). */
export function LiveUsage() {
  const [state, reload] = useRepository((session) => api.usage(session.repository_id));

  if (state.kind === "loading") {
    return (
      <>
        {header}
        <TableSkeleton label="Loading usage" rows={3} />
      </>
    );
  }
  if (state.kind === "disconnected") {
    return (
      <>
        {header}
        <ConnectFirst>Limits and budgets belong to the connected repository.</ConnectFirst>
      </>
    );
  }
  if (state.kind === "error") {
    return (
      <>
        {header}
        <LoadError title="Couldn't load usage" message={state.message} onRetry={reload} />
      </>
    );
  }

  const { limits, usage } = state.data;
  const resets = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", timeZoneName: "short" }).format(
    new Date(usage.resets_at * 1000),
  );
  const items = [
    { label: "Runs in progress", used: usage.active_runs, max: limits.max_active_runs },
    { label: "GitHub Actions runs today", used: usage.checks_today, max: limits.checks_per_day },
    ...(usage.model_enabled ? [{ label: "Model calls today", used: usage.model_calls_today, max: limits.model_calls_per_day }] : []),
  ];

  return (
    <>
      {header}
      <div className="two-col">
        <Card title="Today" id="limits" flush footer={<span>Daily budgets reset at {resets}</span>}>
          <UsageList items={items} label="Usage today" />
        </Card>
        <Card title="What happens at a limit" id="per-run">
          <dl className="detail-list">
            <dt>Runs in progress</dt>
            <dd>
              Another run waits, planned, and starts when one finishes.
              {usage.waiting_runs > 0 ? (
                <>
                  {" "}
                  <Link className="text-link" href={routes.runs}>
                    {usage.waiting_runs === 1 ? "1 run is waiting" : `${usage.waiting_runs} runs are waiting`}
                  </Link>
                  .
                </>
              ) : null}
            </dd>
            <dt>GitHub Actions runs</dt>
            <dd>A run that would go over today&apos;s budget stops before it starts anything.</dd>
            <dt>Model calls</dt>
            <dd>
              {usage.model_enabled
                ? "Plans come from the policy alone, which costs nothing, and say so."
                : "No model is configured, so every plan comes from the policy alone."}
            </dd>
            <dt>Time per run</dt>
            <dd>
              At most {limits.max_execution_minutes} minutes, or the policy&apos;s limit if lower. A run that goes over stops, and
              its later results don&apos;t count.
            </dd>
            <dt>Automatic retries</dt>
            <dd>
              {limits.max_retries_per_check === 0
                ? "Off: failed checks are never retried on their own."
                : `At most ${limits.max_retries_per_check} per check, or the policy's limit if lower, and only for infrastructure failures.`}
            </dd>
          </dl>
        </Card>
      </div>
    </>
  );
}
