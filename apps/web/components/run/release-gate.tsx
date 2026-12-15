"use client";

import { useState, type FormEvent } from "react";
import { api, type Because, type Decision, type LiveRun } from "@/lib/api";
import { apiUrl } from "@/lib/routes";
import { conditionLabels, toolLabels } from "@/lib/run-format";
import { IconExternal } from "../icons";
import { Notice } from "../ui/notice";
import { Status } from "../ui/status";
import { toast } from "../ui/toast";
import { useRunMode } from "./run-mode";

/** `release::NOTE_LIMIT` on the API. */
const NOTE_LIMIT = 500;

const decidable: LiveRun["status"][] = ["awaiting_approval", "checks_passed", "blocked"];

function becauseLabel(because: Because) {
  switch (because.kind) {
    case "required":
      return "Required for every change";
    case "condition":
      return conditionLabels[because.condition] ?? because.condition;
    case "evidence":
      return `Called for by ${toolLabels[because.from] ?? because.from}`;
  }
}

const dateTime = (seconds: number) =>
  new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(new Date(seconds * 1000));

/**
 * The release gate's verdict (FR-11) and the maintainer's decision (FR-13,
 * FR-14). Shown once the checks have settled.
 */
export function ReleaseGate({
  run,
  repositoryId,
  onUpdated,
}: {
  run: LiveRun;
  repositoryId: number;
  onUpdated: (run: LiveRun) => void;
}) {
  const { readOnly } = useRunMode();
  const gate = run.gate ?? null;
  const decision = run.decision ?? null;
  if (!gate && !decision && run.status !== "checks_passed") return null;
  const blocking = gate ? gate.checks.filter((c) => c.blocker).length + gate.blockers.length : 0;

  return (
    <section className="card" aria-labelledby="release-title">
      <header className="card-header">
        <h2 className="card-title" id="release-title">
          Release gate
        </h2>
        {gate ? (
          <Status
            tone={gate.ready ? "success" : "danger"}
            label={gate.ready ? "Satisfied" : blocking === 1 ? "1 problem" : `${blocking} problems`}
          />
        ) : null}
      </header>
      <div className="card-body release">
        <p className="muted">
          Judged on its own against {gate?.policy_version ? `policy v${gate.policy_version}` : "the release policy"}, not against the plan.
          Every check the policy requires for this change needs a result GitHub recorded for commit{" "}
          <span className="mono">{run.head_sha.slice(0, 7)}</span>.
        </p>

        {gate ? (
          <>
            {gate.blockers.length > 0 && (
              <Notice compact tone="danger" title="Blocking the whole run">
                <ul>
                  {gate.blockers.map((b) => (
                    <li key={b}>{b}</li>
                  ))}
                </ul>
              </Notice>
            )}
            {gate.checks.length > 0 && (
              <div className="table-scroll" role="region" aria-label="Required checks" tabIndex={0}>
                <table className="table">
                  <thead>
                    <tr>
                      <th scope="col">Check</th>
                      <th scope="col">Result</th>
                    </tr>
                  </thead>
                  <tbody>
                    {gate.checks.map((c) => (
                      <tr key={c.check}>
                        <td>
                          {toolLabels[c.check] ?? c.check}
                          <div className="cell-sub release-why">{c.because.map(becauseLabel).join(" · ")}</div>
                        </td>
                        <td>
                          {c.satisfied_by ? (
                            <span className="release-result">
                              <Status tone="success" label="Counts" />
                              {c.satisfied_by.html_url ? (
                                <a href={c.satisfied_by.html_url} target="_blank" rel="noreferrer" className="release-link">
                                  Run {c.satisfied_by.workflow_run_id}
                                  <IconExternal size={12} />
                                </a>
                              ) : null}
                            </span>
                          ) : (
                            <span className="release-result">
                              <Status tone="danger" label="Blocking" />
                              <span className="cell-sub release-why">{c.blocker}</span>
                            </span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </>
        ) : (
          <p className="muted">This run finished before the gate existed. It&apos;s evaluated when you approve.</p>
        )}

        {decision ? (
          <DecisionRecord run={run} decision={decision} repositoryId={repositoryId} />
        ) : decidable.includes(run.status) ? (
          readOnly ? (
            <p className="muted">A maintainer of the sandbox repository approves or rejects this run. Visitors can&apos;t.</p>
          ) : (
            <DecisionForm run={run} repositoryId={repositoryId} onUpdated={onUpdated} />
          )
        ) : null}
      </div>
    </section>
  );
}

function DecisionForm({
  run,
  repositoryId,
  onUpdated,
}: {
  run: LiveRun;
  repositoryId: number;
  onUpdated: (run: LiveRun) => void;
}) {
  const [note, setNote] = useState("");
  const [working, setWorking] = useState<"approve" | "reject" | null>(null);
  const [confirmingReject, setConfirmingReject] = useState(false);
  const [failure, setFailure] = useState<{ title: string; message: string; blockers: string[] } | null>(null);
  const canApprove = run.status !== "blocked";

  async function decide(approve: boolean) {
    if (working) return;
    setWorking(approve ? "approve" : "reject");
    const result = await api.decideRun(repositoryId, run.id, {
      approve,
      head_sha: run.head_sha,
      plan_revision: run.plan?.revision ?? 0,
      note: note.trim() || undefined,
    });
    setWorking(null);
    if (!result.ok) {
      setFailure({
        title: approve ? "Not approved" : "Not rejected",
        message: result.data.message,
        blockers: result.data.blockers ?? [],
      });
      return;
    }
    setFailure(null);
    onUpdated(result.data.run);
    toast(approve ? "Release approved" : "Run rejected");
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    if (canApprove) decide(true);
  }

  return (
    <form className="release-decision" onSubmit={submit} aria-labelledby="decision-title">
      <h3 className="release-decision-title" id="decision-title">
        {canApprove ? "Approve this release" : "Reject this run"}
      </h3>
      <div className="field">
        <label className="field-label" htmlFor="decision-note">
          Note <span className="muted">(optional)</span>
        </label>
        <textarea
          className="input textarea"
          id="decision-note"
          name="note"
          rows={2}
          maxLength={NOTE_LIMIT}
          value={note}
          onChange={(e) => setNote(e.target.value)}
          aria-describedby="decision-note-hint"
        />
        <span className="field-hint" id="decision-note-hint">
          Kept with the decision{canApprove ? " and in the release manifest" : ""}.
        </span>
      </div>
      {failure && (
        <Notice compact tone="danger" role="alert" title={failure.title}>
          {failure.message}
          {failure.blockers.length > 0 && (
            <ul>
              {failure.blockers.map((b) => (
                <li key={b}>{b}</li>
              ))}
            </ul>
          )}
        </Notice>
      )}
      <div className="form-actions">
        {confirmingReject ? (
          <>
            <span>Reject commit {run.head_sha.slice(0, 7)}? This run can&apos;t be approved afterwards.</span>
            <button type="button" className="button button-danger" onClick={() => decide(false)} aria-disabled={working ? true : undefined}>
              {working === "reject" ? <span className="button-spinner" aria-hidden="true" /> : null}
              {working === "reject" ? "Rejecting…" : "Reject"}
            </button>
            <button type="button" className="button button-secondary" onClick={() => setConfirmingReject(false)}>
              Cancel
            </button>
          </>
        ) : (
          <>
            {canApprove && (
              <button type="submit" className="button button-primary" aria-disabled={working ? true : undefined}>
                {working === "approve" ? <span className="button-spinner" aria-hidden="true" /> : null}
                {working === "approve" ? "Approving…" : "Approve release"}
              </button>
            )}
            <button type="button" className="button button-secondary" onClick={() => setConfirmingReject(true)}>
              Reject…
            </button>
          </>
        )}
      </div>
      <p className="field-hint">
        {canApprove
          ? `Approving records a release-ready decision and an evidence manifest for commit ${run.head_sha.slice(0, 7)}. It deploys nothing. `
          : ""}
        Only maintainers (Maintain or Admin on GitHub) can decide, and only while this commit is the pull request&apos;s head.
      </p>
    </form>
  );
}

function DecisionRecord({ run, decision, repositoryId }: { run: LiveRun; decision: Decision; repositoryId: number }) {
  const b = decision.binding;
  const current = run.status === "release_ready" || run.status === "rejected";
  const { readOnly } = useRunMode();
  const manifestUrl = apiUrl(`repositories/${repositoryId}/runs/${encodeURIComponent(run.id)}/manifest`);
  return (
    <div className="release-decision" aria-labelledby="decision-title">
      <h3 className="release-decision-title" id="decision-title">
        {decision.approved ? "Approved" : "Rejected"} by {decision.by}
        <span className="muted"> · {dateTime(decision.at)}</span>
      </h3>
      {!current && decision.approved && (
        <Notice compact tone="warning" title="This approval no longer applies">
          A newer commit replaced the run it approved.
        </Notice>
      )}
      {decision.note && <blockquote className="release-note">{decision.note}</blockquote>}
      {decision.approved && (
        <dl className="release-binding" aria-label="What the approval is bound to">
          <div>
            <dt>Commit</dt>
            <dd className="mono">{b.head_sha}</dd>
          </div>
          <div>
            <dt>Policy</dt>
            <dd>{b.policy_version ? `Version ${b.policy_version}` : "Recommended policy"} · plan revision {b.plan_revision}</dd>
          </div>
          <div>
            <dt>Build</dt>
            <dd className="mono">{b.build_digest ?? "—"}</dd>
          </div>
          <div>
            <dt>Preview</dt>
            <dd>
              {b.preview_url ? (
                <a href={b.preview_url} target="_blank" rel="noreferrer" className="release-link">
                  {b.preview_url.replace(/^https:\/\//, "")}
                  <IconExternal size={12} />
                </a>
              ) : b.preview_workflow_run_id ? (
                `Checked by run ${b.preview_workflow_run_id}`
              ) : (
                "—"
              )}
            </dd>
          </div>
          <div>
            <dt>Manifest</dt>
            <dd className="mono">{decision.manifest_digest ?? "—"}</dd>
          </div>
          {decision.approved && !readOnly ? (
            <div className="wide">
              <dt>Stored in</dt>
              <dd>
                {decision.archive ? (
                  <span className="mono break-anywhere">
                    s3://{decision.archive.bucket}/{decision.archive.key}
                  </span>
                ) : (
                  <span className="muted">Not in the evidence bucket yet. Downloading the manifest tries again.</span>
                )}
              </dd>
            </div>
          ) : null}
        </dl>
      )}
      {decision.approved && current && !readOnly && (
        <div className="form-actions">
          <a className="button button-secondary" href={manifestUrl} download>
            Download manifest
          </a>
        </div>
      )}
    </div>
  );
}
