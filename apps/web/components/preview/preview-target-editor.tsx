"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import {
  api,
  type PolicyIssue,
  type PreviewTarget,
  type PreviewTargetInput,
  type PreviewTargetListing,
  type Session,
  type TargetField,
  type VariablesCheck,
} from "@/lib/api";
import { routes } from "@/lib/routes";
import { Card } from "../ui/card";
import { FieldIssues, issuesId } from "../ui/field-issues";
import { Notice } from "../ui/notice";
import { PageHeader } from "../ui/page-header";
import { Badge, Status } from "../ui/status";
import { toast } from "../ui/toast";

type Load =
  | { kind: "loading" }
  | { kind: "disconnected" }
  | { kind: "error"; message: string }
  | { kind: "ready"; session: Session; listing: PreviewTargetListing };

type Outcome = { kind: "none" } | { kind: "unchanged" } | { kind: "invalid"; errors: PolicyIssue[] } | { kind: "failed"; message: string };

const fields: { name: TargetField; label: string; hint: string; placeholder: string; mono?: boolean }[] = [
  { name: "region", label: "AWS region", hint: "Where the Amplify app runs.", placeholder: "us-west-2", mono: true },
  {
    name: "amplify_app_id",
    label: "Amplify app ID",
    hint: "In the Amplify console under App settings → General, starting with “d”.",
    placeholder: "d1a2b3c4d5e6f7",
    mono: true,
  },
  {
    name: "branch",
    label: "Preview branch",
    hint: "The Amplify branch previews deploy to. Never the default branch or a production branch.",
    placeholder: "stackspan-preview",
    mono: true,
  },
  {
    name: "role_arn",
    label: "Preview role ARN",
    hint: "The workflow assumes this role through GitHub OIDC. Stackspan stores only the ARN and never holds AWS credentials.",
    placeholder: "arn:aws:iam::123456789012:role/stackspan-preview",
    mono: true,
  },
  { name: "health_path", label: "Health check path", hint: "Checked on the preview after each deploy.", placeholder: "/api/health", mono: true },
];

/**
 * Preview target editor (PRD §6.1 step 4, FR-12): where previews deploy, and
 * whether the repository variables the preview workflow reads match it.
 */
export function PreviewTargetEditor() {
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const run = useRef(0);

  const fetchTarget = useCallback(async () => {
    const id = ++run.current;
    setLoad({ kind: "loading" });
    const session = await api.session();
    if (id !== run.current) return;
    if (!session.ok) {
      setLoad(session.status === 401 ? { kind: "disconnected" } : { kind: "error", message: session.data.message });
      return;
    }
    const listing = await api.previewTarget(session.data.repository_id);
    if (id !== run.current) return;
    setLoad(listing.ok ? { kind: "ready", session: session.data, listing: listing.data } : { kind: "error", message: listing.data.message });
  }, []);

  useEffect(() => {
    fetchTarget();
  }, [fetchTarget]);

  if (load.kind === "loading") {
    return (
      <>
        <PageHeader title="Preview target" />
        <div className="target-layout" role="status" aria-label="Loading the preview target">
          <div className="card skeleton-card">
            <span className="skeleton" style={{ inlineSize: "30%", blockSize: 16 }} />
            {Array.from({ length: 5 }, (_, i) => (
              <span key={i} className="skeleton" style={{ inlineSize: "100%", blockSize: 56 }} />
            ))}
          </div>
          <div className="card skeleton-card">
            <span className="skeleton" style={{ inlineSize: "40%", blockSize: 16 }} />
            <span className="skeleton" style={{ inlineSize: "100%", blockSize: 120 }} />
          </div>
        </div>
      </>
    );
  }
  if (load.kind === "disconnected") {
    return (
      <>
        <PageHeader title="Preview target" />
        <Notice
          tone="info"
          title="Connect a repository first"
          actions={
            <Link className="button button-secondary" href={routes.connectRepository}>
              Connect a repository
            </Link>
          }
        >
          The preview target belongs to a repository. Connect one, then come back to set where its previews deploy.
        </Notice>
      </>
    );
  }
  if (load.kind === "error") {
    return (
      <>
        <PageHeader title="Preview target" />
        <Notice
          tone="danger"
          title="Couldn't load the preview target"
          actions={
            <button type="button" className="button button-secondary" onClick={fetchTarget}>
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

function LiveEditor({ session, listing }: { session: Session; listing: PreviewTargetListing }) {
  const [saved, setSaved] = useState<PreviewTarget | null>(listing.target);
  const [variables, setVariables] = useState<VariablesCheck | null>(listing.variables);
  const [draft, setDraft] = useState<PreviewTargetInput>(() => (listing.target ? inputOf(listing.target) : listing.starter));
  const [issues, setIssues] = useState<PolicyIssue[]>(listing.issues);
  const [outcome, setOutcome] = useState<Outcome>({ kind: "none" });
  const [saving, setSaving] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);

  const set = (name: TargetField, value: string) => {
    setDraft((current) => ({ ...current, [name]: value }));
    setOutcome((current) => (current.kind === "unchanged" ? { kind: "none" } : current));
  };

  const focusField = (field: string) => formRef.current?.querySelector<HTMLElement>(`[data-field="${field}"] input`)?.focus();

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    if (saved?.valid && sameInput(inputOf(saved), draft)) {
      setOutcome({ kind: "unchanged" });
      return;
    }
    setSaving(true);
    const result = await api.savePreviewTarget(session.repository_id, draft);
    setSaving(false);

    if (result.ok) {
      setSaved(result.data.target);
      setDraft(inputOf(result.data.target));
      setVariables(result.data.variables);
      setIssues(result.data.issues);
      setOutcome({ kind: "none" });
      const warnings = result.data.issues.filter((i) => i.severity === "warning").length;
      toast(warnings ? `Preview target saved with ${warnings === 1 ? "1 warning" : `${warnings} warnings`}` : "Preview target saved");
      return;
    }
    if (result.status === 422 && result.data.issues) {
      setIssues(result.data.issues);
      const errors = result.data.issues.filter((i) => i.severity === "error");
      setOutcome({ kind: "invalid", errors });
      if (errors[0]) focusField(errors[0].field);
      return;
    }
    setOutcome({ kind: "failed", message: result.data.message });
  }

  const issuesFor = (field: string) => issues.filter((i) => i.field === field);
  const previewUrl = derivedUrl(draft);

  return (
    <>
      <PageHeader
        title="Preview target"
        description="Where Stackspan deploys previews of a change before anything reaches production."
        meta={
          <>
            <span className="mono">{session.repository}</span>
            {saved?.valid ? <Badge>Saved</Badge> : <Badge variant="outline">Not saved</Badge>}
          </>
        }
      />

      <div className="target-layout">
        <Card title="AWS Amplify" id="target">
          <form className="form" onSubmit={onSubmit} noValidate ref={formRef}>
            {saved && !saved.valid && (
              <Notice compact tone="warning" title="The saved target no longer passes the checks">
                The repository changed since it was saved, so previews are paused. Fix the highlighted fields and save again.
              </Notice>
            )}

            <div className="field-grid">
              {fields.map(({ name, label, hint, placeholder, mono }) => (
                <FieldIssues key={name} field={name} issues={issuesFor(name)}>
                  {(describedBy, invalid) => (
                    <div className="field" data-field={name} data-wide={name === "role_arn" || undefined}>
                      <label className="field-label" htmlFor={`target-${name}`}>
                        {label}
                      </label>
                      <input
                        className={mono ? "input mono" : "input"}
                        id={`target-${name}`}
                        name={name}
                        value={draft[name]}
                        placeholder={placeholder}
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        onChange={(e) => set(name, e.target.value.trim())}
                        aria-describedby={[`target-${name}-hint`, describedBy].filter(Boolean).join(" ")}
                        aria-invalid={invalid || undefined}
                      />
                      <span className="field-hint" id={`target-${name}-hint`}>
                        {name === "branch" ? `${hint} Here that's ${session.default_branch}.` : hint}
                      </span>
                    </div>
                  )}
                </FieldIssues>
              ))}
            </div>

            <dl className="target-url">
              <dt>Preview address</dt>
              <dd className="mono">{previewUrl ?? "Appears once the app ID and branch are filled in."}</dd>
            </dl>

            <SaveOutcome outcome={outcome} onFocusField={focusField} />

            <div className="form-actions">
              <button className="button button-primary" type="submit" aria-disabled={saving || undefined}>
                {saving ? <span className="button-spinner" aria-hidden="true" /> : null}
                {saving ? "Saving…" : "Save target"}
              </button>
              <p className="form-status" role="status">
                {outcome.kind === "unchanged" ? "No changes since the last save. Nothing to save." : ""}
              </p>
            </div>
          </form>
        </Card>

        <VariablesCard
          repository={session.repository}
          repositoryId={session.repository_id}
          saved={saved?.valid ? saved : null}
          variables={variables}
          onChecked={setVariables}
        />
      </div>
    </>
  );
}

/**
 * The repository variables the preview workflow reads. Stackspan only reads
 * them; the person sets them, so the role and app stay under their control.
 */
function VariablesCard({
  repository,
  repositoryId,
  saved,
  variables,
  onChecked,
}: {
  repository: string;
  repositoryId: number;
  saved: PreviewTarget | null;
  variables: VariablesCheck | null;
  onChecked: (variables: VariablesCheck | null) => void;
}) {
  const [checking, setChecking] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  async function recheck() {
    if (checking) return;
    setChecking(true);
    const result = await api.previewVariables(repositoryId);
    setChecking(false);
    if (!result.ok) {
      setFailure(result.data.message);
      return;
    }
    setFailure(null);
    const wasReady = variables?.status === "checked" && variables.ready;
    const ready = result.data.variables?.status === "checked" && result.data.variables.ready;
    onChecked(result.data.variables);
    if (ready && !wasReady) toast("All repository variables match. Step 4 is done.");
  }

  const checkAgain = (
    <button type="button" className="button button-secondary" onClick={recheck} aria-disabled={checking || undefined}>
      {checking ? <span className="button-spinner" aria-hidden="true" /> : null}
      {checking ? "Checking…" : "Check again"}
    </button>
  );
  const settingsUrl = `https://github.com/${repository}/settings/variables/actions`;

  let body;
  if (!saved) {
    body = <p className="empty-inline muted">Save the target to see which variables the preview workflow needs.</p>;
  } else if (failure) {
    body = (
      <Notice compact tone="danger" title="Couldn't check the variables" actions={checkAgain}>
        {failure}
      </Notice>
    );
  } else if (!variables || variables.status === "unavailable") {
    body = (
      <Notice compact tone="danger" title="Couldn't read the repository variables" actions={checkAgain}>
        {variables?.message ?? "GitHub isn't configured on the API server."}
      </Notice>
    );
  } else if (variables.status === "missing_permission") {
    body = (
      <Notice compact tone="warning" title="Stackspan can't read repository variables yet" actions={checkAgain}>
        {variables.message}
      </Notice>
    );
  } else {
    const missing = variables.variables.filter((v) => !v.matches);
    body = (
      <>
        {variables.ready ? (
          <Notice compact tone="success" title="Every variable matches">
            The preview workflow will deploy to <span className="mono">{saved.preview_url}</span>.
          </Notice>
        ) : (
          <Notice
            compact
            tone="warning"
            title={`${missing.length === 1 ? "1 variable needs" : `${missing.length} variables need`} setting`}
            actions={
              <>
                <a className="button button-secondary" href={settingsUrl} target="_blank" rel="noreferrer">
                  Open GitHub settings
                </a>
                {checkAgain}
              </>
            }
          >
            Set them under Settings → Secrets and variables → Actions → Variables, or run the commands below. Then check again.
          </Notice>
        )}
        <div className="table-scroll">
          <table className="table">
            <thead>
              <tr>
                <th scope="col">Variable</th>
                <th scope="col">Expected</th>
                <th scope="col">In repository</th>
              </tr>
            </thead>
            <tbody>
              {variables.variables.map((v) => (
                <tr key={v.name}>
                  <th scope="row" className="mono">
                    {v.name}
                  </th>
                  <td className="mono">{v.expected}</td>
                  <td>
                    {v.matches ? (
                      <Status tone="success" label={v.actual === null ? "Default" : "Matches"} />
                    ) : v.actual === null ? (
                      <Status tone="danger" label="Not set" />
                    ) : (
                      <span className="variable-actual">
                        <Status tone="danger" label="Differs" />
                        <span className="mono muted">{v.actual}</span>
                      </span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {missing.length > 0 && <CopyCommands commands={missing.map((v) => `gh variable set ${v.name} --body "${v.expected}" --repo ${repository}`)} />}
      </>
    );
  }

  return (
    <Card title="Repository variables" id="variables">
      <div className="variables-body">{body}</div>
    </Card>
  );
}

function CopyCommands({ commands }: { commands: string[] }) {
  const [copied, setCopied] = useState(false);
  const text = commands.join("\n");
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      toast("Couldn't copy. Select the commands and copy them instead.");
    }
  }
  return (
    <div className="command-block">
      <div className="command-head">
        <span className="field-label">With the GitHub CLI</span>
        <button type="button" className="button button-secondary button-small" onClick={copy}>
          <span className="copy-label" data-copied={copied || undefined}>
            <span>Copy</span>
            <span>Copied</span>
          </span>
        </button>
      </div>
      <pre className="mono">{text}</pre>
    </div>
  );
}

function SaveOutcome({ outcome, onFocusField }: { outcome: Outcome; onFocusField: (field: string) => void }) {
  if (outcome.kind === "invalid") {
    const count = outcome.errors.length;
    return (
      <Notice tone="danger" role="alert" title={`Not saved: fix ${count === 1 ? "1 problem" : `${count} problems`}`}>
        <ul>
          {outcome.errors.map((issue) => (
            <li key={`${issue.field}-${issue.message}`}>
              <a
                href={`#${issuesId(issue.field)}`}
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

function inputOf(target: PreviewTarget): PreviewTargetInput {
  const { region, amplify_app_id, branch, role_arn, health_path } = target;
  return { region, amplify_app_id, branch, role_arn, health_path };
}

function sameInput(a: PreviewTargetInput, b: PreviewTargetInput) {
  return (Object.keys(a) as TargetField[]).every((k) => a[k] === b[k]);
}

/** Mirrors `PreviewTarget::preview_url` so the address shows while typing. */
function derivedUrl({ amplify_app_id, branch }: PreviewTargetInput): string | null {
  if (!/^d[a-z0-9]{1,19}$/.test(amplify_app_id) || !/^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(branch)) return null;
  return `https://${branch}.${amplify_app_id}.amplifyapp.com`;
}
