import { apiUrl } from "./routes";

/** Shapes returned by the Rust API (services/api). Keep in step with its routes. */

export type Session = {
  repository_id: number;
  repository: string;
  default_branch: string;
  login: string;
  expires_at: number;
};

/** `intent_core::release_policy::PolicyDocument`. */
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

/** `intent_core::onboarding::TemplateReport`, or why the check couldn't run. */
export type TemplateCheck =
  | {
      status: "checked";
      branch: string;
      ready: boolean;
      files: { path: string; purpose: string; present: boolean; remedy?: string }[];
    }
  | { status: "unavailable"; message: string };

/** A response the caller has to handle: the status and the parsed JSON body. */
export type ApiResult<T> = { ok: true; status: number; data: T } | { ok: false; status: number; data: ApiError };

export type ApiError = {
  error: string;
  message: string;
  issues?: PolicyIssue[];
  current_version?: number | null;
};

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
    return { ok: false, status: 0, data: { error: "unreachable", message: "The Intent API is not reachable. Is it running?" } };
  }
  const data = await response.json().catch(() => ({ error: "invalid_response", message: "The API sent an unexpected response." }));
  return response.ok ? { ok: true, status: response.status, data: data as T } : { ok: false, status: response.status, data: data as ApiError };
}

export const api = {
  session: () => call<Session>("session"),
  templates: () => call<{ repository: string; templates: TemplateCheck }>("github/templates"),
  policies: (repositoryId: number) => call<PolicyListing>(`repositories/${repositoryId}/policies`),
  savePolicy: (repositoryId: number, expectedVersion: number | null, policy: PolicyDocument) =>
    call<{ version: StoredPolicy; issues: PolicyIssue[] }>(`repositories/${repositoryId}/policies`, {
      method: "POST",
      body: { expected_version: expectedVersion, policy },
    }),
};
