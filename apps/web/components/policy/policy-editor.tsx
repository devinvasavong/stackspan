"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { api, type LimitName, type PolicyDocument, type PolicyIssue, type PolicyListing, type Session, type StoredPolicy } from "@/lib/api";
import { routes } from "@/lib/routes";
import { Card } from "../ui/card";
import { PageHeader } from "../ui/page-header";
import { Notice } from "../ui/notice";
import { Badge } from "../ui/status";
import { toast } from "../ui/toast";

type Load =
  | { kind: "loading" }
  | { kind: "disconnected" }
  | { kind: "error"; message: string }
  | { kind: "ready"; session: Session; listing: PolicyListing };

/** What the last save attempt did. Errors stay until the next attempt. */
type Outcome =
  | { kind: "none" }
  | { kind: "unchanged"; version: number }
  | { kind: "invalid"; errors: PolicyIssue[] }
  | { kind: "conflict"; current: number | null }
  | { kind: "failed"; message: string };

const limitLabels: Record<LimitName, string> = {
  max_execution_minutes: "Max execution minutes",
  max_plan_revisions: "Max plan revisions",
  max_transient_retries_per_node: "Transient retries per node",
  max_model_calls: "Max model calls",
};

/**
 * Release policy editor (PRD §6.1 step 3, FR-04). With a connected repository
 * it edits real versions through the API; without one it shows `sample`.
 */
export function PolicyEditor({ sample }: { sample: ReactNode }) {
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const run = useRef(0);

  const fetchPolicy = useCallback(async () => {
    const id = ++run.current;
    setLoad({ kind: "loading" });
    const session = await api.session();
    if (id !== run.current) return;
    if (!session.ok) {
      setLoad(session.status === 401 ? { kind: "disconnected" } : { kind: "error", message: session.data.message });
      return;
    }
    const listing = await api.policies(session.data.repository_id);
    if (id !== run.current) return;
    setLoad(listing.ok ? { kind: "ready", session: session.data, listing: listing.data } : { kind: "error", message: listing.data.message });
  }, []);

  useEffect(() => {
    fetchPolicy();
  }, [fetchPolicy]);

  if (load.kind === "loading") {
    return (
      <>
        <PageHeader title="Release policy" />
        <PolicySkeleton />
      </>
    );
  }
  if (load.kind === "disconnected") {
    return (
      <>
        <Notice
          tone="info"
          title="You're looking at sample data"
          actions={
            <Link className="button button-secondary" href={routes.connectRepository}>
              Connect a repository
            </Link>
          }
        >
          Connect a repository to edit its live policy and save versions.
        </Notice>
        {sample}
      </>
    );
  }
  if (load.kind === "error") {
    return (
      <>
        <PageHeader title="Release policy" />
        <Notice
          tone="danger"
          title="Couldn't load the release policy"
          actions={
            <button type="button" className="button button-secondary" onClick={fetchPolicy}>
              Try again
            </button>
          }
        >
          {load.message}
        </Notice>
      </>
    );
  }
  return <LiveEditor session={load.session} listing={load.listing} />;
}

/** The editor's shape while it loads, so nothing jumps when it arrives. */
function PolicySkeleton() {
  return (
    <div className="policy-layout policy-loading" role="status" aria-label="Loading the release policy">
      <div className="card skeleton-card">
        <span className="skeleton" style={{ inlineSize: "30%", blockSize: 16 }} />
        <span className="skeleton" style={{ inlineSize: "60%", blockSize: 12 }} />
        {Array.from({ length: 4 }, (_, i) => (
          <span key={i} className="skeleton" style={{ inlineSize: "100%", blockSize: 64 }} />
        ))}
      </div>
      <div className="card skeleton-card">
        <span className="skeleton" style={{ inlineSize: "40%", blockSize: 16 }} />
        <span className="skeleton" style={{ inlineSize: "100%", blockSize: 40 }} />
      </div>
    </div>
  );
}

function LiveEditor({ session, listing }: { session: Session; listing: PolicyListing }) {
  const [versions, setVersions] = useState<StoredPolicy[]>(listing.versions);
  const latest = versions[0] ?? null;
  const file = listing.repository_file;

  const [draft, setDraft] = useState<PolicyDocument>(
    () => latest?.policy ?? (file?.status === "found" ? file.policy : listing.starter),
  );
  const [issues, setIssues] = useState<PolicyIssue[]>(file?.status === "found" && !latest ? file.issues : []);
  const [outcome, setOutcome] = useState<Outcome>({ kind: "none" });
  const [saving, setSaving] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);

  const source: ReactNode = latest ? (
    <p className="muted" id="policy-source">
      Editing version {latest.version}. Saving creates version {latest.version + 1}; earlier versions never change.
    </p>
  ) : file?.status === "found" ? (
    <p className="muted" id="policy-source">
      Starting from <code>intent.policy.yml</code> on {session.default_branch}. Nothing is saved until you save version 1.
    </p>
  ) : file?.status === "invalid" ? (
    <Notice compact tone="warning" id="policy-source" title={`intent.policy.yml on ${session.default_branch} isn't a valid policy`}>
      {file.message} Starting from the recommended policy instead.
    </Notice>
  ) : file?.status === "unavailable" ? (
    <Notice compact tone="warning" id="policy-source" title="Couldn't read intent.policy.yml">
      {file.message} Starting from the recommended policy instead.
    </Notice>
  ) : (
    <p className="muted" id="policy-source">
      {file?.status === "missing" ? `No intent.policy.yml on ${session.default_branch}. ` : ""}Starting from the recommended policy.
    </p>
  );

  const update = (change: (release: PolicyDocument["release"]) => PolicyDocument["release"]) => {
    setDraft((current) => ({ ...current, release: change(current.release) }));
    // "No changes" is no longer true once something changes.
    setOutcome((current) => (current.kind === "unchanged" ? { kind: "none" } : current));
  };

  const focusField = (field: string) =>
    formRef.current?.querySelector<HTMLElement>(`[data-field="${field}"] input, [data-field="${field}"] select`)?.focus();

  const toggleRequired = (check: string, on: boolean) =>
    update((r) => ({
      ...r,
      required_checks: on ? orderLike(listing.catalog.checks, [...r.required_checks, check]) : r.required_checks.filter((c) => c !== check),
    }));

  const toggleCondition = (when: string, check: string, on: boolean) =>
    update((r) => {
      const existing = r.conditions.find((c) => c.when === when)?.require ?? [];
      const require = on ? orderLike(listing.catalog.checks, [...existing, check]) : existing.filter((c) => c !== check);
      // A condition with no checks is the same as no rule, so drop it.
      const others = r.conditions.filter((c) => c.when !== when);
      const conditions = require.length > 0 ? [...others, { when, require }] : others;
      return { ...r, conditions: orderLike(listing.catalog.conditions, conditions, (c) => c.when) };
    });

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    if (latest && JSON.stringify(latest.policy) === JSON.stringify(draft)) {
      setOutcome({ kind: "unchanged", version: latest.version });
      return;
    }
    setSaving(true);
    const result = await api.savePolicy(session.repository_id, latest?.version ?? null, draft);
    setSaving(false);

    if (result.ok) {
      const saved = result.data.version.version;
      const warnings = result.data.issues.filter((i) => i.severity === "warning").length;
      setVersions((current) => [result.data.version, ...current]);
      setIssues(result.data.issues);
      setOutcome({ kind: "none" });
      toast(warnings ? `Saved version ${saved} with ${warnings === 1 ? "1 warning" : `${warnings} warnings`}` : `Saved version ${saved}`);
      return;
    }
    if (result.status === 422 && result.data.issues) {
      setIssues(result.data.issues);
      const errors = result.data.issues.filter((i) => i.severity === "error");
      setOutcome({ kind: "invalid", errors });
      if (errors[0]) focusField(errors[0].field);
      return;
    }
    if (result.status === 409) {
      setOutcome({ kind: "conflict", current: result.data.current_version ?? null });
      return;
    }
    setOutcome({ kind: "failed", message: result.data.message });
  }

  const issuesFor = (field: string) => issues.filter((i) => i.field === field);
  const formIssues = issues.filter((i) => i.field === "version" || i.field === "environment");
  const nextVersion = (latest?.version ?? 0) + 1;

  return (
    <>
      <PageHeader
        title="Release policy"
        meta={
          <>
            <span className="mono">{session.repository}</span>
            {latest ? <Badge>v{latest.version} active</Badge> : <Badge variant="outline">No saved version</Badge>}
          </>
        }
      />

      <div className="policy-layout">
        <Card title="Edit policy" id="edit-policy">
          <form className="form" onSubmit={onSubmit} noValidate ref={formRef} aria-describedby="policy-source">
            {source}
            {formIssues.map((issue) => (
              <p key={issue.message} className="field-error">
                {issue.message}
              </p>
            ))}

            <FieldIssues field="required_checks" issues={issuesFor("required_checks")}>
              {(describedBy, invalid) => (
                <fieldset className="fieldset" data-field="required_checks" aria-describedby={describedBy}>
                  <legend>Required checks</legend>
                  <p className="field-hint">Every change needs passing evidence for these.</p>
                  <div className="checks">
                    {listing.catalog.checks.map((check) => (
                      <label className="check" key={check}>
                        <input
                          type="checkbox"
                          checked={draft.release.required_checks.includes(check)}
                          onChange={(e) => toggleRequired(check, e.target.checked)}
                          aria-invalid={invalid || undefined}
                        />
                        <span className="mono">{check}</span>
                      </label>
                    ))}
                  </div>
                </fieldset>
              )}
            </FieldIssues>

            <fieldset className="fieldset">
              <legend>Conditions</legend>
              <p className="field-hint">Extra checks when a change touches these areas. Checks required for every change aren&apos;t listed.</p>
              <div className="condition-list">
                {listing.catalog.conditions.map((when) => {
                  const require = draft.release.conditions.find((c) => c.when === when)?.require ?? [];
                  const field = `conditions.${when}`;
                  // Only checks that add something, plus any the rule already has
                  // so a redundant one can still be removed.
                  const options = listing.catalog.checks.filter(
                    (check) => !draft.release.required_checks.includes(check) || require.includes(check),
                  );
                  return (
                    <FieldIssues key={when} field={field} issues={issuesFor(field)}>
                      {(describedBy, invalid) => (
                        <fieldset className="condition" data-field={field} aria-describedby={describedBy}>
                          <legend className="mono">{when}</legend>
                          <div className="checks checks-compact">
                            {options.map((check) => (
                              <label className="check" key={check}>
                                <input
                                  type="checkbox"
                                  checked={require.includes(check)}
                                  onChange={(e) => toggleCondition(when, check, e.target.checked)}
                                  aria-invalid={invalid || undefined}
                                />
                                <span className="mono">{check}</span>
                              </label>
                            ))}
                          </div>
                        </fieldset>
                      )}
                    </FieldIssues>
                  );
                })}
              </div>
            </fieldset>

            <fieldset className="fieldset">
              <legend>Approval and limits</legend>
              <div className="field-grid">
                <FieldIssues field="approval.authorized_role" issues={issuesFor("approval.authorized_role")}>
                  {(describedBy, invalid) => (
                    <div className="field" data-field="approval.authorized_role">
                      <label className="field-label" htmlFor="approval-role">
                        Approver role
                      </label>
                      <select
                        className="select"
                        id="approval-role"
                        value={draft.release.approval.authorized_role}
                        onChange={(e) => update((r) => ({ ...r, approval: { ...r.approval, authorized_role: e.target.value } }))}
                        aria-describedby={describedBy}
                        aria-invalid={invalid || undefined}
                      >
                        {listing.catalog.approver_roles.map((role) => (
                          <option key={role} value={role}>
                            {role[0].toUpperCase() + role.slice(1)}
                          </option>
                        ))}
                      </select>
                    </div>
                  )}
                </FieldIssues>
                {listing.catalog.limits.map(({ name, min, max }) => {
                  const field = `limits.${name}`;
                  return (
                    <FieldIssues key={name} field={field} issues={issuesFor(field)}>
                      {(describedBy, invalid) => (
                        <div className="field" data-field={field}>
                          <label className="field-label" htmlFor={`limit-${name}`}>
                            {limitLabels[name]}
                          </label>
                          <input
                            className="input"
                            id={`limit-${name}`}
                            type="number"
                            inputMode="numeric"
                            min={min}
                            max={max}
                            value={Number.isFinite(draft.release.limits[name]) ? draft.release.limits[name] : ""}
                            onChange={(e) =>
                              update((r) => ({ ...r, limits: { ...r.limits, [name]: e.target.value === "" ? Number.NaN : Number(e.target.value) } }))
                            }
                            aria-describedby={[`limit-${name}-range`, describedBy].filter(Boolean).join(" ")}
                            aria-invalid={invalid || undefined}
                          />
                          <span className="field-hint" id={`limit-${name}-range`}>
                            {min} to {max}
                          </span>
                        </div>
                      )}
                    </FieldIssues>
                  );
                })}
              </div>
            </fieldset>

            <SaveOutcome outcome={outcome} onFocusField={focusField} />

            <div className="form-actions">
              <button className="button button-primary" type="submit" aria-disabled={saving || undefined}>
                {saving ? <span className="button-spinner" aria-hidden="true" /> : null}
                {saving ? "Saving…" : `Save as version ${nextVersion}`}
              </button>
              <p className="form-status" role="status">
                {outcome.kind === "unchanged" ? `No changes since version ${outcome.version}. Nothing to save.` : ""}
              </p>
            </div>
          </form>
        </Card>

        <Card title="Versions" id="versions" flush>
          {versions.length === 0 ? (
            <p className="empty-inline muted">No versions saved yet. Saving creates version 1.</p>
          ) : (
            <ol className="list">
              {versions.map((version, index) => (
                <li key={version.version}>
                  <div className="list-main">
                    <span className="list-title">Version {version.version}</span>
                    <span className="list-sub">
                      {formatTime(version.created_at)} · {version.created_by}
                    </span>
                  </div>
                  {index === 0 && <Badge>Active</Badge>}
                </li>
              ))}
            </ol>
          )}
        </Card>
      </div>
    </>
  );
}

/**
 * Why the last save didn't happen, and the way out: an error summary that
 * links to each field, a conflict with Reload, or a failure with Try again.
 */
function SaveOutcome({ outcome, onFocusField }: { outcome: Outcome; onFocusField: (field: string) => void }) {
  if (outcome.kind === "invalid") {
    const count = outcome.errors.length;
    return (
      <Notice tone="danger" role="alert" title={`Not saved: fix ${count === 1 ? "1 problem" : `${count} problems`}`}>
        <ul>
          {outcome.errors.map((issue) => (
            <li key={`${issue.field}-${issue.message}`}>
              <a
                href={`#issues-${issue.field.replace(/[^a-z0-9_-]/gi, "-")}`}
                onClick={(event) => {
                  event.preventDefault();
                  onFocusField(issue.field);
                }}
              >
                {issue.message}
              </a>
            </li>
          ))}
        </ul>
      </Notice>
    );
  }
  if (outcome.kind === "conflict") {
    return (
      <Notice
        tone="warning"
        role="alert"
        title={outcome.current ? `Version ${outcome.current} was saved while you were editing` : "The saved versions changed while you were editing"}
        actions={
          <button type="button" className="button button-secondary" onClick={() => window.location.reload()}>
            Reload
          </button>
        }
      >
        Your changes weren't saved, so nothing was overwritten. Reload to start from the newest version; edits on this page will be lost.
      </Notice>
    );
  }
  if (outcome.kind === "failed") {
    return (
      <Notice
        tone="danger"
        role="alert"
        title="Not saved"
        actions={
          <button type="submit" className="button button-secondary">
            Try again
          </button>
        }
      >
        {outcome.message} Your changes are still here.
      </Notice>
    );
  }
  return null;
}

/**
 * Renders a field and the issues the API reported for it. The child gets the
 * id of the messages (for aria-describedby) and whether any is an error.
 */
function FieldIssues({
  field,
  issues,
  children,
}: {
  field: string;
  issues: PolicyIssue[];
  children: (describedBy: string | undefined, invalid: boolean) => ReactNode;
}) {
  const id = `issues-${field.replace(/[^a-z0-9_-]/gi, "-")}`;
  const invalid = issues.some((i) => i.severity === "error");
  return (
    <div className="field-with-issues">
      {children(issues.length > 0 ? id : undefined, invalid)}
      {issues.length > 0 && (
        <div id={id}>
          {issues.map((issue) => (
            <p key={issue.message} className={issue.severity === "error" ? "field-error" : "field-warning"}>
              {issue.severity === "warning" && <span className="visually-hidden">Warning: </span>}
              {issue.message}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}

/** Sorts `items` in the order their keys appear in `order`, without duplicates. */
function orderLike<T>(order: string[], items: T[], key: (item: T) => string = (item) => item as unknown as string): T[] {
  const unique = new Map(items.map((item) => [key(item), item]));
  return [...unique.values()].sort((a, b) => order.indexOf(key(a)) - order.indexOf(key(b)));
}

function formatTime(seconds: number): string {
  return new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(new Date(seconds * 1000));
}
