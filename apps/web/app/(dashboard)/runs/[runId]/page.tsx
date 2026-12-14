import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { IconBranch, IconClock, IconCommit, IconExternal, IconGlobe, IconLock, IconRepo } from "@/components/icons";
import { ExecutionGraph } from "@/components/run/execution-graph";
import { LogView } from "@/components/run/log-view";
import { Disclosure } from "@/components/ui/disclosure";
import { UsageList } from "@/components/ui/meter";
import { PageHeader } from "@/components/ui/page-header";
import { Badge, Status, StatusIcon } from "@/components/ui/status";
import { routes } from "@/lib/routes";
import { getRepository, getRun, policyVersions, runs } from "@/lib/sample-data";
import { checkStatus, isActive, nodeStatus, runStatus } from "@/lib/status";

type Props = { params: Promise<{ runId: string }> };

export function generateStaticParams() {
  return runs.map((run) => ({ runId: run.id }));
}

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const run = getRun((await params).runId);
  return { title: run ? `#${run.prNumber} ${run.title}` : "Run not found" };
}

// Data sources: GET /runs/:id and GET /runs/:id/events (PRD §11).
export default async function RunPage({ params }: Props) {
  const run = getRun((await params).runId);
  if (!run) notFound();

  const repo = getRepository(run.repositoryId);
  const policy = policyVersions.find((p) => p.version === run.policyVersion);
  const status = runStatus[run.status];
  const satisfied = run.checks.filter((c) => c.status === "satisfied").length;
  const gateMet = satisfied === run.checks.length;
  const canApprove = run.status === "awaiting_approval";

  return (
    <>
      <PageHeader
        title={`#${run.prNumber} ${run.title}`}
        meta={
          <>
            <Status tone={status.tone} label={status.label} />
            <span className="icon-text">
              <IconRepo size={14} /> {repo?.fullName}
            </span>
            <span className="icon-text">
              <IconClock size={14} /> {run.duration}
            </span>
          </>
        }
        actions={
          <>
            {isActive(run.status) && (
              <button className="button button-secondary" type="button">
                Cancel run
              </button>
            )}
            {run.approval ? (
              <span className="badge badge-neutral">Approved by {run.approval.actor}</span>
            ) : (
              <button className="button button-primary" type="button" disabled={!canApprove} aria-describedby="approval-state">
                {!canApprove && <IconLock size={14} />} Approve
              </button>
            )}
          </>
        }
      />

      {run.blockedReason && (
        <div className="callout callout-danger" role="note">
          <StatusIcon tone="danger" />
          <p>
            <strong>Blocked.</strong> {run.blockedReason}.
          </p>
        </div>
      )}
      {run.supersededBy && (
        <div className="callout" role="note">
          <StatusIcon tone="neutral" />
          <p>
            Superseded by commit <span className="mono">{run.supersededBy}</span>.
          </p>
        </div>
      )}

      <section className="card" aria-labelledby="run-details-title">
        <header className="card-header">
          <h2 className="card-title" id="run-details-title">
            Details
          </h2>
          {run.execution === "recorded" && <Badge variant="outline">Recorded</Badge>}
        </header>
        <dl className="details">
          <div className="wide">
            <dt>Source</dt>
            <dd>
              <span className="icon-text">
                <IconBranch size={14} /> <span className="mono">{run.branch}</span>
              </span>
            </dd>
            <dd>
              <span className="icon-text">
                <IconCommit size={14} /> <span className="mono">{run.commitSha}</span>
                <span className="truncate">{run.commitMessage}</span>
              </span>
            </dd>
          </div>
          <div>
            <dt>Started</dt>
            <dd>
              {run.startedAt} · {run.startedAgo}
            </dd>
          </div>
          <div>
            <dt>Environment</dt>
            <dd>
              <span className="icon-text">
                <IconGlobe size={14} /> Preview
              </span>
            </dd>
          </div>
          <div>
            <dt>Policy</dt>
            <dd>
              <Link className="text-link" href={routes.policy}>
                preview-release v{run.policyVersion}
              </Link>
            </dd>
          </div>
          <div>
            <dt>Plan</dt>
            <dd>Revision {run.activePlanRevision}</dd>
          </div>
          <div>
            <dt>Release gate</dt>
            <dd>
              <Status tone={gateMet ? "success" : run.status === "blocked" ? "danger" : "pending"} label={`${satisfied} of ${run.checks.length} required`} />
            </dd>
          </div>
          <div>
            <dt>Preview</dt>
            <dd>
              {run.previewUrl ? (
                <a className="text-link icon-text" href={run.previewUrl} target="_blank" rel="noreferrer">
                  {run.previewUrl.replace("https://", "")} <IconExternal size={12} />
                </a>
              ) : (
                <span className="muted">Not deployed</span>
              )}
            </dd>
          </div>
        </dl>
      </section>

      <section className="card" aria-labelledby="graph-title">
        <header className="card-header">
          <h2 className="card-title" id="graph-title">
            Execution graph
          </h2>
          <span className="muted card-header-meta">Revision {run.activePlanRevision}</span>
        </header>
        <ExecutionGraph nodes={run.nodes} revision={run.activePlanRevision} />
      </section>

      <section className="card disclosures" aria-label="Run record">
        <Disclosure
          title="Plan revisions"
          meta={`${run.revisions.length}`}
        >
          <ol className="revisions">
            {run.revisions.map((rev) => (
              <li key={rev.revision}>
                <span className="revision-number">{rev.revision}</span>
                <div>
                  <p className="revision-summary">{rev.summary}</p>
                  <p className="muted">{rev.reason}</p>
                </div>
                <time className="mono muted">{rev.at}</time>
              </li>
            ))}
          </ol>
        </Disclosure>

        <Disclosure
          title="Policy evaluation"
          meta={`${satisfied} of ${run.checks.length} satisfied`}
          status={<StatusIcon tone={gateMet ? "success" : run.status === "blocked" ? "danger" : "pending"} label={gateMet ? "Satisfied" : "Not satisfied"} />}
          open={run.status === "blocked"}
        >
          <div className="table-scroll inset-table" role="region" aria-label="Policy evaluation" tabIndex={0}>
            <table className="table">
              <thead>
                <tr>
                  <th scope="col">Check</th>
                  <th scope="col">Required by</th>
                  <th scope="col">Status</th>
                </tr>
              </thead>
              <tbody>
                {run.checks.map((check) => (
                  <tr key={check.check}>
                    <td className="mono">{check.check}</td>
                    <td className="muted">{check.requiredBy}</td>
                    <td>
                      <Status {...checkStatus[check.status]} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Disclosure>

        <Disclosure title="Evidence" meta={`${run.evidence.length} records`}>
          <div className="table-scroll inset-table" role="region" aria-label="Evidence" tabIndex={0}>
            <table className="table">
              <thead>
                <tr>
                  <th scope="col">Check</th>
                  <th scope="col">Provider run</th>
                  <th scope="col">Artifact</th>
                  <th scope="col">Result</th>
                  <th scope="col" className="num">Recorded</th>
                </tr>
              </thead>
              <tbody>
                {run.evidence.map((item) => (
                  <tr key={item.check}>
                    <td className="mono">{item.check}</td>
                    <td className="mono">
                      {item.providerRunId} · attempt {item.attempt}
                    </td>
                    <td className="mono muted">{item.digest ?? "—"}</td>
                    <td>
                      <Status {...(item.status === "pending" ? nodeStatus.queued : nodeStatus[item.status])} />
                    </td>
                    <td className="num mono muted">{item.recordedAt ?? "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Disclosure>

        <Disclosure title="Decision log" meta={`${run.log.length} lines`} open id="log">
          <LogView lines={run.log} />
        </Disclosure>

        {policy && (
          <Disclosure title="Limits" meta={`${run.budget.modelCalls} of ${policy.limits.maxModelCalls} model calls`}>
            <UsageList
              label="Run limits"
              items={[
                { label: "Plan revisions", used: run.budget.revisions, max: policy.limits.maxPlanRevisions },
                { label: "Model calls", used: run.budget.modelCalls, max: policy.limits.maxModelCalls },
                { label: "Execution minutes", used: run.budget.minutes, max: policy.limits.maxExecutionMinutes },
              ]}
            />
          </Disclosure>
        )}

        <Disclosure
          title="Approval"
          meta="Maintainer"
          status={
            run.approval ? (
              <StatusIcon tone="success" label="Approved" />
            ) : (
              <span className="status-icon tone-pending" role="img" aria-label="Locked">
                <IconLock size={10} />
              </span>
            )
          }
        >
          <p id="approval-state" className="approval-state">
            {run.approval
              ? `Approved by ${run.approval.actor} at ${run.approval.at}. Bound to ${run.commitSha}, policy v${run.policyVersion}, revision ${run.activePlanRevision}.`
              : `Available when all ${run.checks.length} required checks are satisfied.`}
          </p>
        </Disclosure>
      </section>
    </>
  );
}
