"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { IconCheck } from "@/components/icons";
import { Notice, type NoticeTone } from "@/components/ui/notice";
import { StatusIcon } from "@/components/ui/status";
import { toast } from "@/components/ui/toast";
import { api, type Session, type TemplateCheck } from "@/lib/api";
import { apiUrl, routes } from "@/lib/routes";

const installUrl = apiUrl("github/install");

/**
 * What GitHub's install callback reported (`?result=` from GET /github/setup):
 * a bold lead that says what happened, what to do, and the fix as a button.
 * "connected" is handled separately, once the session says which repository.
 */
const RESULTS: Record<string, { tone: NoticeTone; title: string; body: ReactNode; action?: "install" | "configure" }> = {
  all_repositories: {
    tone: "warning",
    title: "Select exactly one repository",
    body: "The app was installed on all of your repositories. Intent works on one at a time: on GitHub, choose “Only select repositories” and pick one.",
    action: "configure",
  },
  multiple_repositories: {
    tone: "warning",
    title: "Select exactly one repository",
    body: "More than one repository is selected. On GitHub, leave only the repository Intent should release.",
    action: "configure",
  },
  no_repository: {
    tone: "warning",
    title: "No repository selected",
    body: "The app is installed but can't see any repository. On GitHub, pick the one Intent should release.",
    action: "configure",
  },
  pending_approval: {
    tone: "info",
    title: "Waiting for an organization owner",
    body: "GitHub sent the install request to an owner of the organization. Come back here once they approve it.",
  },
  invalid_state: {
    tone: "danger",
    title: "The install link expired",
    body: "It was opened more than 10 minutes ago or in another browser. Start the install again from here.",
    action: "install",
  },
  authorization_failed: {
    tone: "danger",
    title: "GitHub declined the sign-in",
    body: "The authorization probably expired before it came back. Start the install again.",
    action: "install",
  },
  installation_not_accessible: {
    tone: "danger",
    title: "Your account can't access that installation",
    body: "Install the app from a GitHub account that owns or administers the repository.",
    action: "install",
  },
  github_unavailable: {
    tone: "danger",
    title: "GitHub couldn't be reached",
    body: "Nothing was changed. Try the install again in a moment.",
    action: "install",
  },
  missing_code: {
    tone: "danger",
    title: "GitHub didn't send an authorization code",
    body: (
      <>
        In the GitHub App's settings, turn on <strong>Request user authorization (OAuth) during installation</strong>, then install again.
      </>
    ),
    action: "install",
  },
  github_not_configured: {
    tone: "danger",
    title: "The API isn't connected to a GitHub App",
    body: (
      <>
        Fill in <code>services/api/.env</code> from <code>.env.example</code> and restart the API.
      </>
    ),
  },
};

type Policy = { kind: "loading" } | { kind: "none" } | { kind: "saved"; version: number } | { kind: "error"; message: string };

type Load =
  | { kind: "loading" }
  | { kind: "unreachable" }
  | { kind: "disconnected" }
  | { kind: "connected"; session: Session };

type StepState = "done" | "current" | "waiting";
type Step = { title: string; body: ReactNode; state: StepState; action: ReactNode };

/** Onboarding (PRD §6.1) as a live checklist: each step reads its real state from the API. */
export function ConnectSteps({ result }: { result?: string }) {
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const [templates, setTemplates] = useState<TemplateCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkedAt, setCheckedAt] = useState<Date | null>(null);
  const [policy, setPolicy] = useState<Policy>({ kind: "loading" });
  const [notice, setNotice] = useState<string | null>(result ?? null);
  const run = useRef(0);

  const refresh = useCallback(async () => {
    const id = ++run.current;
    setLoad({ kind: "loading" });
    const session = await api.session();
    if (id !== run.current) return;
    if (!session.ok) {
      setLoad(session.status === 0 ? { kind: "unreachable" } : { kind: "disconnected" });
      return;
    }
    setLoad({ kind: "connected", session: session.data });
    const [check, listing] = await Promise.all([api.templates(), api.policies(session.data.repository_id)]);
    if (id !== run.current) return;
    setTemplates(check.ok ? check.data.templates : { status: "unavailable", message: check.data.message });
    setCheckedAt(new Date());
    if (!listing.ok) setPolicy({ kind: "error", message: listing.data.message });
    else if (listing.data.versions.length === 0) setPolicy({ kind: "none" });
    else setPolicy({ kind: "saved", version: listing.data.versions[0].version });
  }, []);

  useEffect(() => {
    // The notice is kept in state; drop ?result= so a reload doesn't repeat it.
    if (result) window.history.replaceState(null, "", routes.connectRepository);
    refresh();
  }, [result, refresh]);

  async function checkAgain() {
    if (checking) return;
    setChecking(true);
    const response = await api.templates();
    setChecking(false);
    const next: TemplateCheck = response.ok ? response.data.templates : { status: "unavailable", message: response.data.message };
    setTemplates(next);
    setCheckedAt(new Date());
    if (next.status === "checked" && next.ready) toast("All three files found. Step 2 is done.");
  }

  const session = load.kind === "connected" ? load.session : null;
  const ready = templates?.status === "checked" && templates.ready;

  const step1: Step = session
    ? {
        title: "Install the GitHub App",
        body: (
          <>
            Connected <strong>{session.repository}</strong> as {session.login}.
          </>
        ),
        state: "done",
        action: (
          <a className="button button-secondary" href={installUrl}>
            Change repository
          </a>
        ),
      }
    : {
        title: "Install the GitHub App",
        body: "Select exactly one repository. Intent requests read, workflow dispatch and checks permissions.",
        state: load.kind === "loading" ? "waiting" : "current",
        action:
          load.kind === "loading" ? (
            <Pending label="Checking" />
          ) : (
            <a className="button button-primary" href={installUrl}>
              Install on GitHub
            </a>
          ),
      };

  const recheck = (
    <button type="button" className="button button-secondary" onClick={checkAgain} aria-disabled={checking || undefined}>
      {checking ? <span className="button-spinner" aria-hidden="true" /> : null}
      {checking ? "Checking…" : "Check again"}
    </button>
  );
  const lastChecked = checkedAt ? (
    <span className="step-meta">Checked at {checkedAt.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit", second: "2-digit" })}</span>
  ) : null;

  const step2: Step = {
    title: "Verify workflow templates",
    body: "intent-ci.yml, intent-preview.yml and intent.policy.yml must exist on the default branch.",
    state: !session ? "waiting" : ready ? "done" : "current",
    action: !session ? <Pending label="Waiting" /> : templates === null ? <Pending label="Checking" /> : ready ? null : recheck,
  };
  if (session && templates?.status === "checked") {
    const missing = templates.files.filter((file) => !file.present);
    step2.body = templates.ready ? (
      <>All three files are on {templates.branch}.</>
    ) : (
      <>
        {missing.length === 1 ? "1 file is" : `${missing.length} files are`} missing from {templates.branch}:
        <ul className="step-files">
          {missing.map((file) => (
            <li key={file.path}>
              <code>{file.path}</code> {file.purpose.toLowerCase()}
            </li>
          ))}
        </ul>
        Copy {missing.length === 1 ? "it" : "them"} from <code>templates/repository</code> in the Intent repository, push, then check again.{" "}
        {lastChecked}
      </>
    );
  } else if (session && templates?.status === "unavailable") {
    step2.body = (
      <Notice compact tone="danger" title="Couldn't check the files" actions={<a className="button button-secondary" href={installUrl}>Reconnect</a>}>
        {templates.message} {lastChecked}
      </Notice>
    );
  }

  const step3: Step = {
    title: "Set the release policy",
    body: "Choose required checks, conditions, approval and limits.",
    state: !ready ? "waiting" : policy.kind === "saved" ? "done" : "current",
    action: !ready ? (
      <Pending label="Waiting" />
    ) : policy.kind === "loading" ? (
      <Pending label="Checking" />
    ) : (
      <Link className={`button ${policy.kind === "saved" ? "button-secondary" : "button-primary"}`} href={routes.policy}>
        {policy.kind === "saved" ? "Edit policy" : "Open policy editor"}
      </Link>
    ),
  };
  if (ready && policy.kind === "saved") step3.body = <>Version {policy.version} is active.</>;
  if (ready && policy.kind === "error") {
    step3.body = (
      <Notice compact tone="danger" title="Saved versions couldn't be read">
        {policy.message}
      </Notice>
    );
  }

  const later = (title: string, body: string): Step => ({ title, body, state: "waiting", action: <Pending label="Waiting" /> });
  const steps = [
    step1,
    step2,
    step3,
    later("Configure the preview target", "Pick an isolated AWS Amplify app. No production credentials."),
    later("Enable pull request events", "New pull requests and pushes start runs against the exact commit."),
  ];

  return (
    <>
      <div className="notice-stack">
        {load.kind === "unreachable" ? (
          <Notice
            tone="danger"
            title="Can't reach the Intent API"
            actions={
              <button type="button" className="button button-secondary" onClick={refresh}>
                Try again
              </button>
            }
          >
            {installUrl.includes("localhost") ? (
              <>
                Start it from the repository root with <code>./scripts/with-local-aws.sh cargo run -p intent-api</code>, then try again.
              </>
            ) : (
              "It may be restarting. Try again in a moment."
            )}
          </Notice>
        ) : null}
        <CallbackNotice result={notice} session={session} loading={load.kind === "loading"} onDismiss={() => setNotice(null)} />
      </div>

      <ol className="steps" aria-busy={load.kind === "loading"}>
        {steps.map((step, index) => (
          <li className="step" key={step.title} data-state={step.state} aria-current={step.state === "current" ? "step" : undefined}>
            <span className="step-marker">
              {step.state === "done" ? (
                <>
                  <IconCheck size={14} strokeWidth={3} aria-hidden="true" />
                  <span className="visually-hidden">Done:</span>
                </>
              ) : (
                <span aria-hidden="true">{index + 1}</span>
              )}
            </span>
            <div className="step-copy">
              <h2>{step.title}</h2>
              <div className="step-body">{step.body}</div>
            </div>
            {step.action}
          </li>
        ))}
      </ol>
    </>
  );
}

/** The outcome of the GitHub install, shown once when GitHub sends the user back. */
function CallbackNotice({
  result,
  session,
  loading,
  onDismiss,
}: {
  result: string | null;
  session: Session | null;
  loading: boolean;
  onDismiss: () => void;
}) {
  if (!result) return null;
  if (result === "connected") {
    // Shown once the session says which repository, so it never names the wrong one.
    if (loading || !session) return null;
    return (
      <Notice tone="success" title={`Connected ${session.repository}`} onDismiss={onDismiss}>
        The GitHub App can see this repository and nothing else. Next, Intent checks the workflow templates below.
      </Notice>
    );
  }
  const known = RESULTS[result];
  if (!known) return null;
  return (
    <Notice
      tone={known.tone}
      title={known.title}
      onDismiss={onDismiss}
      actions={
        known.action ? (
          <a className="button button-secondary" href={installUrl}>
            {known.action === "configure" ? "Configure on GitHub" : "Install again"}
          </a>
        ) : undefined
      }
    >
      {known.body}
    </Notice>
  );
}

function Pending({ label }: { label: string }) {
  return (
    <span className="step-locked">
      <StatusIcon tone="pending" /> {label}
    </span>
  );
}
