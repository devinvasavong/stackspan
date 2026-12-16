import { apiUrl } from "./routes";

/** Shapes returned by the Rust API (services/api). Keep in step with its routes. */

export type Session = {
  repository_id: number;
  repository: string;
  default_branch: string;
  login: string;
  expires_at: number;
};

/** What this sign-in can connect. Empty once it ends. */
export type RepositoryChoices = {
  repositories: { id: number; repository: string }[];
  /** There were more than the API could remember. */
  more: boolean;
};

/** `stackspan_core::release_policy::PolicyDocument`. */
export type PolicyDocument = {
  version: number;
  release: {
    environment: string;
    required_checks: string[];
    conditions: { when: string; require: string[] }[];
    approval: { required_for: string; authorized_role: string };
    limits: Record<LimitName, number>;
  };
};

export type LimitName = "max_execution_minutes" | "max_plan_revisions" | "max_transient_retries_per_node" | "max_model_calls";

export type PolicyIssue = { field: string; severity: "error" | "warning"; message: string };

export type StoredPolicy = { version: number; created_by: string; created_at: number; policy: PolicyDocument };

export type RepositoryFile =
  | { status: "found"; policy: PolicyDocument; issues: PolicyIssue[] }
  | { status: "missing" }
  | { status: "invalid"; message: string }
  | { status: "unavailable"; message: string };

export type PolicyListing = {
  repository: string;
  versions: StoredPolicy[];
  repository_file: RepositoryFile | null;
  starter: PolicyDocument;
  catalog: {
    checks: string[];
    conditions: string[];
    approver_roles: string[];
    limits: { name: LimitName; min: number; max: number }[];
  };
};

/** `stackspan_core::onboarding::TemplateReport`, or why the check couldn't run. */
export type TemplateCheck =
  | {
      status: "checked";
      branch: string;
      ready: boolean;
      files: { path: string; purpose: string; present: boolean; remedy?: string }[];
    }
  | { status: "unavailable"; message: string };

/** `stackspan_core::preview_target::PreviewTargetInput`: what the step 4 form edits. */
export type PreviewTargetInput = {
  region: string;
  amplify_app_id: string;
  branch: string;
  role_arn: string;
  health_path: string;
};

export type TargetField = keyof PreviewTargetInput;

/** A saved target. `preview_url` is derived by the API; null when it no longer validates. */
export type PreviewTarget = PreviewTargetInput & {
  preview_url: string | null;
  updated_by: string;
  updated_at: number;
  valid: boolean;
};

export type VariableStatus = { name: string; expected: string; actual: string | null; matches: boolean };

export type VariablesCheck =
  | { status: "checked"; ready: boolean; variables: VariableStatus[] }
  | { status: "missing_permission"; message: string }
  | { status: "unavailable"; message: string };

export type PreviewTargetListing = {
  repository: string;
  default_branch: string;
  target: PreviewTarget | null;
  issues: PolicyIssue[];
  variables: VariablesCheck | null;
  starter: PreviewTargetInput;
  production_branches: string[];
};

export type ReceivedEvent = {
  event: { repository: string; number: number; action: string; title: string; head_sha: string; head_ref: string; sender: string };
  received_at: number;
  superseded: string | null;
};

/** `store::StoredRun`: one pull request head commit to analyze and check. */
export type LiveRun = {
  id: string;
  repository_id: number;
  repository: string;
  number: number;
  title: string;
  head_sha: string;
  head_ref: string;
  sender: string;
  trigger: string;
  status: RunStatus;
  created_at: number;
  superseded_by: string | null;
  analysis: ChangeAnalysis | null;
  analysis_error: string | null;
  plan: CompiledPlan | null;
  /** The default branch the workflows were dispatched on. */
  base_ref: string;
  jobs: Job[];
  dispatch_error: string | null;
  /** Why the latest read of results from GitHub didn't work. */
  collect_error: string | null;
  /** While dispatching: who holds the run, and since when (seconds since 1970). */
  dispatch_claim?: { id: string; at: number; recovers: boolean } | null;
  /** Plan changes made from check results (`stackspan_core::replan::Revision`). */
  revisions?: Revision[];
  /** The release gate's verdict, once the checks settled. */
  gate?: Gate | null;
  /** A maintainer's approval or rejection. */
  decision?: Decision | null;
  /** The audit history, oldest first (`audit::RunEvent`). */
  events?: RunEvent[];
  /** While planned: why it hasn't started (the repository is at its concurrency limit). */
  waiting?: { reason: string; since: number } | null;
  /** When limit_reached: the operational limit that stopped it. */
  limit?: LimitHit | null;
};

/** `limits::LimitHit`: the operational limit that stopped a run (FR-17). */
export type LimitHit = {
  kind: "execution_time" | "checks_per_day";
  limit: number;
  used: number;
  message: string;
  /** Seconds since 1970. */
  at: number;
};

/** `GET /repositories/{id}/usage`: the server's limits and today's use (UTC). */
export type Usage = {
  limits: {
    max_active_runs: number;
    max_execution_minutes: number;
    max_retries_per_check: number;
    checks_per_day: number;
    model_calls_per_day: number;
  };
  usage: {
    active_runs: number;
    waiting_runs: number;
    checks_today: number;
    model_calls_today: number;
    model_enabled: boolean;
    /** Seconds since 1970: the next midnight UTC. */
    resets_at: number;
  };
};

/** One audit event (FR-15). `actor` is a GitHub login; null is Stackspan or GitHub. */
export type RunEvent = { at: number; actor: string | null } & (
  | { kind: "started"; trigger: string; head_sha: string }
  | { kind: "analyzed"; files: number; conditions: string[] }
  | { kind: "analysis_failed"; reason: string }
  | { kind: "planned"; revision: number; policy_version: number | null; planner: string; checks: string[]; corrections: number }
  | { kind: "plan_revised"; revision: number; added: string[]; from: string; reason: string }
  | { kind: "revision_refused"; from: string; reason: string }
  | { kind: "dispatched"; node: string; attempt: number; workflow_run_id: number | null }
  | { kind: "dispatch_failed"; node: string; attempt: number; reason: string }
  | { kind: "result"; node: string; attempt: number; status: Job["status"]; class: JobFailure["class"] | null; step: string | null; workflow_run_id: number | null }
  | { kind: "retry_requested"; node: string; attempt: number }
  | { kind: "gate_evaluated"; ready: boolean; policy_version: number | null; blockers: number }
  | { kind: "decided"; approved: boolean; manifest_digest: string | null }
  | { kind: "manifest_archived"; bucket: string; key: string }
  | { kind: "refused"; action: string; reason: string }
  | { kind: "superseded"; by_run: string }
  | { kind: "waiting"; reason: string }
  | { kind: "limit_reached"; limit: LimitHit["kind"]; reason: string }
);

/** Why the policy requires a check (`stackspan_core::release::Because`). */
export type Because = { kind: "required" } | { kind: "condition"; condition: string } | { kind: "evidence"; from: string };

/** `stackspan_core::release::Gate`: the release gate's verdict (FR-11). */
export type Gate = {
  ready: boolean;
  policy_version: number | null;
  plan_revision: number;
  checks: {
    check: string;
    because: Because[];
    satisfied_by: { attempt: number; workflow_run_id: number; html_url: string | null; workflow_sha: string; collected_at: number } | null;
    blocker: string | null;
  }[];
  blockers: string[];
  /** Seconds since 1970. */
  evaluated_at: number;
};

/** What an approval is bound to (`stackspan_core::release::Binding`). */
export type Binding = {
  head_sha: string;
  policy_version: number | null;
  plan_revision: number;
  build_digest: string | null;
  preview_workflow_run_id: number | null;
  preview_url: string | null;
};

/** `store::Decision`: a maintainer's decision, with the manifest for an approval. */
export type Decision = {
  approved: boolean;
  by: string;
  /** Seconds since 1970. */
  at: number;
  note: string | null;
  binding: Binding;
  manifest_digest: string | null;
  /** Where the manifest is stored in the S3 evidence bucket, once it is. */
  archive?: { bucket: string; key: string; at: number } | null;
};

/** One plan change from a check's result; `added` is empty when the policy refused it. */
export type Revision = {
  revision: number;
  added: string[];
  reason: string;
  evidence_node: string;
  evidence_attempt: number;
  workflow_run_id: number | null;
  /** Seconds since 1970. */
  at: number;
};

export type RunStatus =
  | "queued"
  | "analyzed"
  | "analysis_failed"
  | "planned"
  | "dispatching"
  | "executing"
  | "dispatch_failed"
  | "checks_passed"
  | "checks_failed"
  | "awaiting_approval"
  | "blocked"
  | "release_ready"
  | "rejected"
  | "limit_reached"
  | "superseded";

/** `stackspan_core::dispatch::Job`: one dispatch of a plan node's workflow. */
export type Job = {
  node_id: string;
  attempt: number;
  workflow: string;
  status: "dispatched" | "dispatch_failed" | "succeeded" | "failed" | "inconclusive";
  workflow_run_id: number | null;
  html_url: string | null;
  /** Seconds since 1970. */
  dispatched_at: number;
  error: string | null;
  /** GitHub's result, once collected (`stackspan_core::results::Evidence`). */
  evidence: {
    conclusion: string | null;
    workflow_sha: string;
    run_attempt: number;
    artifacts: { id: number; name: string; digest: string | null; size_in_bytes: number; expired: boolean }[];
    collected_at: number;
    /** Columns the migration check reported dropped, as `table.column`. */
    dropped_columns?: string[];
  } | null;
  /** For a check that didn't pass (`stackspan_core::failure::Failure`). */
  failure?: JobFailure | null;
};

/** What kind of failure, and whether another attempt starts (FR-10). */
export type JobFailure = {
  class: "infrastructure" | "configuration" | "check_failed" | "integrity";
  /** The workflow step that failed, as GitHub names it. */
  step: string | null;
  retry: boolean;
  retried_by?: string | null;
};

/** `stackspan_core::plan::CompiledPlan`: what may run, after the compiler. */
export type CompiledPlan = {
  revision: number;
  policy_version: number | null;
  nodes: {
    id: string;
    depends_on: string[];
    origin: { kind: "required" } | { kind: "condition"; condition: string } | { kind: "prerequisite" } | { kind: "proposed" } | { kind: "evidence"; from: string };
    reason: string;
  }[];
  summary: string;
  planner: string;
  corrections: string[];
  estimated_minutes: number;
  within_limits: boolean;
};

/** `stackspan_core::change_analysis::ChangeAnalysis`. */
export type ChangeAnalysis = {
  total_files: number;
  additions: number;
  deletions: number;
  files: {
    path: string;
    status: string;
    additions: number;
    deletions: number;
    previous_path: string | null;
    kind: "migration" | "dependency" | "workflow" | "test" | "docs" | "source";
    conditions: string[];
  }[];
  conditions: { condition: string; reason: string; files: string[] }[];
  uncertainty: string[];
  /** What the push that started the run changed. Shown only; the policy matches `files`. */
  push?: {
    before_sha: string;
    total_files: number;
    files: { path: string; status: string; additions: number; deletions: number; previous_path: string | null }[];
    rewrote_history: boolean;
  } | null;
};

/** A response the caller has to handle: the status and the parsed JSON body. */
export type ApiResult<T> = { ok: true; status: number; data: T } | { ok: false; status: number; data: ApiError };

export type ApiError = {
  error: string;
  message: string;
  issues?: PolicyIssue[];
  current_version?: number | null;
  /** For `gate_blocked`: what keeps the run from release. */
  blockers?: string[];
  /** For `scenario_running`: the demo run to watch instead. */
  run_id?: string;
};

/** `GET /demo`: the public demo's scenarios, each with its newest run (sanitized). */
export type DemoListing = {
  /** False when live launches can't run on this server; recordings still can be viewed. */
  available: boolean;
  repository?: string;
  launches_today?: number;
  launches_per_day?: number;
  /** Seconds since 1970: the next midnight UTC. */
  resets_at?: number;
  scenarios: { id: string; pull_request: number; running: boolean; latest_run: LiveRun | null }[];
};

/** `GET /tools`: the fixed execution catalog (PRD §10). */
export type CatalogTool = { name: string; description: string; after: string[]; needs: string[]; minutes: number; workflow: string | null };

/** `GET /integrations`: what the API server is set up with. */
export type Integrations = {
  github: { configured: boolean; app_slug: string | null; webhooks: boolean };
  model: string | null;
  store: "memory" | "dynamodb";
  queue: "in_process" | "sqs";
  demo: string | null;
};

/** A saved real run, replayed in the demo when live launches can't run. */
export type DemoRecording = { scenario: string; recorded_at: number; run: LiveRun };

/**
 * Calls the API with the session cookie. The cookie is HttpOnly and belongs to
 * the API's origin, so only `credentials: "include"` sends it; the page's own
 * JavaScript never sees it.
 */
async function call<T>(path: string, init?: { method: "POST"; body: unknown }): Promise<ApiResult<T>> {
  let response: Response;
  try {
    response = await fetch(apiUrl(path), {
      method: init?.method ?? "GET",
      credentials: "include",
      headers: init ? { "content-type": "application/json" } : undefined,
      body: init ? JSON.stringify(init.body) : undefined,
      cache: "no-store",
    });
  } catch {
    return { ok: false, status: 0, data: { error: "unreachable", message: "The Stackspan API is not reachable. Is it running?" } };
  }
  const data = await response.json().catch(() => ({ error: "invalid_response", message: "The API sent an unexpected response." }));
  return response.ok ? { ok: true, status: response.status, data: data as T } : { ok: false, status: response.status, data: data as ApiError };
}

export const api = {
  previewTarget: (repositoryId: number) => call<PreviewTargetListing>(`repositories/${repositoryId}/preview-target`),
  savePreviewTarget: (repositoryId: number, target: PreviewTargetInput) =>
    call<{ target: PreviewTarget; issues: PolicyIssue[]; variables: VariablesCheck | null }>(`repositories/${repositoryId}/preview-target`, {
      method: "POST",
      body: { target },
    }),
  previewVariables: (repositoryId: number) => call<{ variables: VariablesCheck | null }>(`repositories/${repositoryId}/preview-target/variables`),
  session: () => call<Session>("session"),
  repositories: () => call<RepositoryChoices>("github/repositories"),
  chooseRepository: (repositoryId: number) =>
    call<{ repository: string }>("github/repositories", { method: "POST", body: { repository_id: repositoryId } }),
  runs: (repositoryId: number) => call<{ repository: string; runs: LiveRun[] }>(`repositories/${repositoryId}/runs`),
  usage: (repositoryId: number) => call<Usage>(`repositories/${repositoryId}/usage`),
  demo: () => call<DemoListing>("demo"),
  tools: () => call<{ tools: CatalogTool[] }>("tools"),
  integrations: () => call<Integrations>("integrations"),
  launchDemo: (scenario: string) => call<{ run: LiveRun; progress: string }>("demo/runs", { method: "POST", body: { scenario } }),
  demoRun: (runId: string) => call<{ run: LiveRun }>(`demo/runs/${encodeURIComponent(runId)}`),
  planRun: (repositoryId: number, runId: string) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}/plan`, { method: "POST", body: {} }),
  dispatchRun: (repositoryId: number, runId: string) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}/dispatch`, { method: "POST", body: {} }),
  collectRun: (repositoryId: number, runId: string) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}/collect`, { method: "POST", body: {} }),
  analyzeRun: (repositoryId: number, runId: string) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}/analyze`, { method: "POST", body: {} }),
  retryCheck: (repositoryId: number, runId: string, nodeId: string) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}/retry`, { method: "POST", body: { node_id: nodeId } }),
  decideRun: (repositoryId: number, runId: string, decision: { approve: boolean; head_sha: string; plan_revision: number; note?: string }) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}/decision`, { method: "POST", body: decision }),
  run: (repositoryId: number, runId: string) =>
    call<{ run: LiveRun }>(`repositories/${repositoryId}/runs/${encodeURIComponent(runId)}`),
  events: (repositoryId: number) =>
    call<{ webhooks_configured: boolean; last_event: ReceivedEvent | null }>(`repositories/${repositoryId}/events`),
  templates: () => call<{ repository: string; templates: TemplateCheck }>("github/templates"),
  policies: (repositoryId: number) => call<PolicyListing>(`repositories/${repositoryId}/policies`),
  savePolicy: (repositoryId: number, expectedVersion: number | null, policy: PolicyDocument) =>
    call<{ version: StoredPolicy; issues: PolicyIssue[] }>(`repositories/${repositoryId}/policies`, {
      method: "POST",
      body: { expected_version: expectedVersion, policy },
    }),
};
