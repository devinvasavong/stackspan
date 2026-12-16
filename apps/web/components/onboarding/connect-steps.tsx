"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { IconCheck } from "@/components/icons";
import { Notice, type NoticeTone } from "@/components/ui/notice";
import { StatusIcon } from "@/components/ui/status";
import { toast } from "@/components/ui/toast";
import { api, type PreviewTarget, type ReceivedEvent, type RepositoryChoices, type Session, type TemplateCheck, type VariablesCheck } from "@/lib/api";
import { apiUrl, routes } from "@/lib/routes";
import { RepositoryList } from "../repository/repository-list";

const installUrl = apiUrl("github/install");
/** Signs in without installing again, for an app that's already on the repository. */
const connectUrl = apiUrl("github/connect");

/**
 * What GitHub's install callback reported (`?result=` from GET /github/setup):
 * a bold lead that says what happened, what to do, and the fix as a button.
 * "connected" is handled separately, once the session says which repository,
 * and "multiple_repositories" shows only if the list to choose from is missing.
 */
const RESULTS: Record<string, { tone: NoticeTone; title: string; body: ReactNode; action?: "install" | "configure" | "connect" }> = {
  all_repositories: {
    tone: "warning",
    title: "Select repositories one by one",
    body: "The app was installed on all of your repositories. On GitHub, choose “Only select repositories” and pick the ones Stackspan should release.",
    action: "configure",
  },
  multiple_repositories: {
    tone: "warning",
    title: "Choose a repository",
    body: "The app is installed on more than one repository. Connect again to choose which one to work on.",
    action: "connect",
  },
  no_repository: {
    tone: "warning",
    title: "No repository selected",
    body: "The app is installed but can't see any repository. On GitHub, pick the one Stackspan should release.",
    action: "configure",
  },
  pending_approval: {
    tone: "info",
    title: "Waiting for an organization owner",
    body: "GitHub sent the install request to an owner of the organization. Come back here once they approve it.",
  },
  invalid_state: {
    tone: "danger",
    title: "The app may be installed, but this browser isn't connected",
    body: "The install was started from GitHub's own pages, in another browser, or more than 10 minutes ago. Connect the existing install to finish.",
    action: "connect",
  },
  not_installed: {
    tone: "warning",
    title: "The app isn't installed yet",
    body: "Your GitHub account can't see any install of this app. Install it on the repository Stackspan should release.",
    action: "install",
  },
  authorization_failed: {
    tone: "danger",
    title: "GitHub declined the sign-in",
    body: "It was cancelled, or it expired before it came back. Nothing was changed.",
    action: "connect",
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

type Target =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "loaded"; target: PreviewTarget | null; variables: VariablesCheck | null };

type Events =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "loaded"; configured: boolean; last: ReceivedEvent | null };

type Load =
  | { kind: "loading" }
  | { kind: "unreachable" }
  | { kind: "disconnected" }
  | { kind: "connected"; session: Session };

const NO_CHOICES: RepositoryChoices = { repositories: [], more: false };

type StepState = "done" | "current" | "waiting";
type Step = { title: string; body: ReactNode; state: StepState; action: ReactNode };

/** Onboarding (PRD §6.1) as a live checklist: each step reads its real state from the API. */
export function ConnectSteps({ result }: { result?: string }) {
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const [choices, setChoices] = useState(NO_CHOICES);
  const [switching, setSwitching] = useState(false);
  const [templates, setTemplates] = useState<TemplateCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkedAt, setCheckedAt] = useState<Date | null>(null);
  const [policy, setPolicy] = useState<Policy>({ kind: "loading" });
  const [target, setTarget] = useState<Target>({ kind: "loading" });
  const [events, setEvents] = useState<Events>({ kind: "loading" });
  const [listening, setListening] = useState(false);
  const [notice, setNotice] = useState<string | null>(result ?? null);
  const run = useRef(0);

  const refresh = useCallback(async () => {
    const id = ++run.current;
    setLoad({ kind: "loading" });
    const [session, available] = await Promise.all([api.session(), api.repositories()]);
    if (id !== run.current) return;
    setChoices(available.ok ? available.data : NO_CHOICES);
    if (!session.ok) {
      setLoad(session.status === 0 ? { kind: "unreachable" } : { kind: "disconnected" });
      return;
    }
    setLoad({ kind: "connected", session: session.data });
    const [check, listing, preview, received] = await Promise.all([
      api.templates(),
      api.policies(session.data.repository_id),
      api.previewTarget(session.data.repository_id),
      api.events(session.data.repository_id),
    ]);
    if (id !== run.current) return;
    setTemplates(check.ok ? check.data.templates : { status: "unavailable", message: check.data.message });
    setCheckedAt(new Date());
    if (!listing.ok) setPolicy({ kind: "error", message: listing.data.message });
    else if (listing.data.versions.length === 0) setPolicy({ kind: "none" });
    else setPolicy({ kind: "saved", version: listing.data.versions[0].version });
    setTarget(
      preview.ok ? { kind: "loaded", target: preview.data.target, variables: preview.data.variables } : { kind: "error", message: preview.data.message },
    );
    setEvents(
      received.ok
        ? { kind: "loaded", configured: received.data.webhooks_configured, last: received.data.last_event }
        : { kind: "error", message: received.data.message },
    );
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

  // Nothing else on this page matters until one is chosen.
  const choosing = choices.repositories.length > 0 && (switching || load.kind === "disconnected");

  const step1: Step = session
    ? {
        title: "Install the GitHub App",
        body: (
          <>
            Connected <strong>{session.repository}</strong> as {session.login}.
          </>
        ),
        state: "done",
        action:
          choices.repositories.length > 1 ? (
            <button type="button" className="button button-secondary" onClick={() => setSwitching(true)}>
              Switch repository
            </button>
          ) : (
            <a className="button button-secondary" href={installUrl}>
              Manage on GitHub
            </a>
          ),
      }
    : {
        title: "Install the GitHub App",
        body: "Select the repositories Stackspan should release. It requests read, workflow dispatch and checks permissions.",
        state: load.kind === "loading" ? "waiting" : "current",
        action:
          load.kind === "loading" ? (
            <Pending label="Checking" />
          ) : (
            <div className="step-actions">
              <a className="button button-secondary" href={connectUrl}>
                Connect existing install
              </a>
              <a className="button button-primary" href={installUrl}>
                Install on GitHub
              </a>
            </div>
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
    body: "stackspan-ci.yml, stackspan-preview.yml and stackspan.policy.yml must exist on the default branch.",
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
        Copy {missing.length === 1 ? "it" : "them"} from <code>templates/repository</code> in the Stackspan repository, push, then check again.{" "}
        {lastChecked}
      </>
    );
  } else if (session && templates?.status === "unavailable") {
    step2.body = (
      <Notice compact tone="danger" title="Couldn't check the files" actions={<a className="button button-secondary" href={connectUrl}>Reconnect</a>}>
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

  const policyDone = ready && policy.kind === "saved";
  const saved = target.kind === "loaded" && target.target?.valid ? target.target : null;
  const variables = target.kind === "loaded" ? target.variables : null;
  const targetDone = saved !== null && variables?.status === "checked" && variables.ready;
  const step4: Step = {
    title: "Configure the preview target",
    body: "Pick an isolated AWS Amplify app and a role that can only deploy previews. Stackspan never holds AWS credentials.",
    state: !policyDone ? "waiting" : targetDone ? "done" : "current",
    action: !policyDone ? (
      <Pending label="Waiting" />
    ) : target.kind === "loading" ? (
      <Pending label="Checking" />
    ) : (
      <Link className={`button ${targetDone ? "button-secondary" : "button-primary"}`} href={routes.previewTarget}>
        {targetDone ? "Edit target" : saved ? "Finish setup" : "Configure target"}
      </Link>
    ),
  };
  if (policyDone && target.kind === "error") {
    step4.body = (
      <Notice compact tone="danger" title="The preview target couldn't be read">
        {target.message}
      </Notice>
    );
  } else if (policyDone && saved) {
    if (targetDone) {
      step4.body = (
        <>
          Previews deploy to <code>{saved.preview_url}</code>.
        </>
      );
    } else if (variables?.status === "checked") {
      const unset = variables.variables.filter((v) => !v.matches).length;
      step4.body = `Target saved. ${unset === 1 ? "1 repository variable still needs" : `${unset} repository variables still need`} setting.`;
    } else if (variables?.status === "missing_permission") {
      step4.body = "Target saved. Give the GitHub App read access to repository variables so Stackspan can check them.";
    } else {
      step4.body = "Target saved. The repository variables couldn't be checked; open the target to try again.";
    }
  }

  async function checkEvents() {
    if (!session || listening) return;
    setListening(true);
    const response = await api.events(session.repository_id);
    setListening(false);
    if (!response.ok) {
      setEvents({ kind: "error", message: response.data.message });
      return;
    }
    const arrived = response.data.last_event && !(events.kind === "loaded" && events.last);
    setEvents({ kind: "loaded", configured: response.data.webhooks_configured, last: response.data.last_event });
    if (arrived) toast("Pull request event received. Setup is complete.");
  }

  const last = events.kind === "loaded" ? events.last : null;
  const step5: Step = {
    title: "Enable pull request events",
    body: "New pull requests and pushes start runs against the exact commit.",
    state: !targetDone ? "waiting" : last ? "done" : "current",
    action: !targetDone ? (
      <Pending label="Waiting" />
    ) : events.kind === "loading" ? (
      <Pending label="Checking" />
    ) : last ? null : (
      <button type="button" className="button button-secondary" onClick={checkEvents} aria-disabled={listening || undefined}>
        {listening ? <span className="button-spinner" aria-hidden="true" /> : null}
        {listening ? "Checking…" : "Check again"}
      </button>
    ),
  };
  if (targetDone && events.kind === "error") {
    step5.body = (
      <Notice compact tone="danger" title="Couldn't check for events">
        {events.message}
      </Notice>
    );
  } else if (targetDone && last) {
    step5.body = (
      <>
        Last event: pull request #{last.event.number} {last.event.action} at <code>{last.event.head_sha.slice(0, 7)}</code>
        {last.superseded ? (
          <>
            , replacing <code>{last.superseded.slice(0, 7)}</code>
          </>
        ) : null}
        .
      </>
    );
  } else if (targetDone && events.kind === "loaded" && !events.configured) {
    step5.body = (
      <Notice compact tone="warning" title="The API has no webhook secret">
        Set <code>GITHUB_WEBHOOK_SECRET</code> in <code>services/api/.env</code> to the GitHub App&apos;s webhook secret, then restart the API.
      </Notice>
    );
  } else if (targetDone) {
    step5.body = (
      <>
        In the GitHub App&apos;s settings, set the webhook URL to the API&apos;s <code>/webhooks/github</code> and subscribe to{" "}
        <strong>Pull request</strong> events. Then open a pull request or push to one, and check again.
      </>
    );
  }
  const steps = [
    step1,
    step2,
    step3,
    step4,
    step5,
  ];

  return (
    <>
      <div className="notice-stack">
        {load.kind === "unreachable" ? (
          <Notice
            tone="danger"
            title="Can't reach the Stackspan API"
            actions={
              <button type="button" className="button button-secondary" onClick={refresh}>
                Try again
              </button>
            }
          >
            {installUrl.includes("localhost") ? (
              <>
                Start it from the repository root with <code>./scripts/with-local-aws.sh cargo run -p stackspan-api</code>, then try again.
              </>
            ) : (
              "It may be restarting. Try again in a moment."
            )}
          </Notice>
        ) : null}
        <CallbackNotice result={choosing ? null : notice} session={session} loading={load.kind === "loading"} onDismiss={() => setNotice(null)} />
      </div>

      {choosing ? (
        <RepositoryList
          choices={choices}
          connectedId={session?.repository_id ?? null}
          action={
            session ? (
              <button type="button" className="button button-secondary" onClick={() => setSwitching(false)}>
                Cancel
              </button>
            ) : undefined
          }
        />
      ) : (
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
      )}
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
        Stackspan works only on this repository until you switch. Next, it checks the workflow templates below.
      </Notice>
    );
  }
  const known = RESULTS[result];
  // Wait to see whether there's a list to choose from.
  if (!known || (result === "multiple_repositories" && loading)) return null;
  return (
    <Notice
      tone={known.tone}
      title={known.title}
      onDismiss={onDismiss}
      actions={
        known.action ? (
          <a className="button button-secondary" href={known.action === "connect" ? connectUrl : installUrl}>
            {{ configure: "Configure on GitHub", connect: "Connect existing install", install: "Install on GitHub" }[known.action]}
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
