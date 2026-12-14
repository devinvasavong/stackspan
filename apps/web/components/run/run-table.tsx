import Link from "next/link";
import { routes } from "@/lib/routes";
import { getRepository } from "@/lib/sample-data";
import { checkStatus, runStatus } from "@/lib/status";
import type { Run } from "@/lib/types";
import { Status } from "../ui/status";

/** Run history table (PRD §6.4). `compact` drops secondary columns for the overview. */
export function RunTable({ runs, compact, label }: { runs: Run[]; compact?: boolean; label: string }) {
  return (
    <div className="table-scroll" role="region" aria-label={label} tabIndex={0}>
      {/* Fixed layout: column widths come from the colgroup, not the rows, so filtering never re-flows columns. */}
      <table className={`table table-fixed${compact ? " table-runs-compact" : " table-runs"}`}>
        <colgroup>
          <col />
          <col style={{ width: 176 }} />
          {!compact && <col style={{ width: 136 }} />}
          {!compact && <col style={{ width: 168 }} />}
          {!compact && <col style={{ width: 128 }} />}
          <col style={{ width: 96 }} />
          <col style={{ width: 104 }} />
        </colgroup>
        <thead>
          <tr>
            <th scope="col">Run</th>
            <th scope="col">Status</th>
            {!compact && <th scope="col">Repository</th>}
            {!compact && <th scope="col">Evidence</th>}
            {!compact && <th scope="col">Trigger</th>}
            <th scope="col" className="num">Duration</th>
            <th scope="col" className="num">Started</th>
          </tr>
        </thead>
        <tbody>
          {runs.map((run) => {
            const status = runStatus[run.status];
            const satisfied = run.checks.filter((c) => checkStatus[c.status].tone === "success").length;
            return (
              <tr key={run.id}>
                <td>
                  <Link className="row-link" href={routes.run(run.id)}>
                    #{run.prNumber} {run.title}
                  </Link>
                  <div className="cell-sub">
                    <span className="mono">{run.commitSha}</span> · {run.branch}
                  </div>
                </td>
                <td>
                  <Status tone={status.tone} label={status.label} />
                </td>
                {!compact && <td className="nowrap">{getRepository(run.repositoryId)?.fullName.split("/")[1]}</td>}
                {!compact && (
                  <td className="nowrap">
                    {satisfied} of {run.checks.length} required
                  </td>
                )}
                {!compact && (
                  <td className="nowrap">
                    {run.trigger === "demo" ? `Demo ${run.scenario}` : "Pull request"}
                  </td>
                )}
                <td className="num">{run.duration}</td>
                <td className="num muted">{run.startedAgo}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
