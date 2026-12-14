/**
 * Domain types for the dashboard, mirroring the PRD data model (§12).
 * Sample data in `lib/sample-data.ts` uses these shapes, so pages can switch
 * to API responses (PRD §11) without changing their props.
 */

/** Run state machine (PRD §9). */
export type RunStatus =
  | "queued"
  | "analyzing"
  | "planning"
  | "validating"
  | "executing"
  | "replanning"
  | "evaluating"
  | "awaiting_approval"
  | "release_ready"
  | "rejected"
  | "blocked"
  | "failed"
  | "timed_out"
  | "superseded"
  | "cancelled";

export type NodeStatus = "pending" | "queued" | "running" | "passed" | "failed" | "skipped";

export type CheckStatus = "satisfied" | "unmet" | "unavailable" | "pending";

/** Tool identifiers from the fixed execution catalog (PRD §10). */
export type ToolId =
  | "build"
  | "unit_tests"
  | "dependency_scan"
  | "integration_tests"
  | "migration_compatibility"
  | "deploy_preview"
  | "preview_health"
  | "read_job_logs";

/** Why a node is in the plan. */
export type NodeOrigin = "policy" | "condition" | "agent";

export type Repository = {
  id: string;
  fullName: string;
  defaultBranch: string;
  installation: "installed" | "missing";
  trustedWorkflowRef: string;
  previewTarget: string;
  templates: { name: string; present: boolean }[];
  policyVersion: number;
};

export type PlanNode = {
  id: string;
  tool: ToolId;
  label: string;
  origin: NodeOrigin;
  status: NodeStatus;
  /** Column and row in the rendered graph. */
  col: number;
  row: number | "center";
  dependsOn: string[];
  duration?: string;
  note?: string;
  addedInRevision: number;
};

export type PlanRevision = {
  revision: number;
  at: string;
  summary: string;
  reason: string;
  validation: "valid" | "rejected";
};

export type PolicyCheck = {
  check: ToolId;
  requiredBy: string;
  status: CheckStatus;
};

export type LogLevel = "info" | "warn" | "plan" | "error";

export type LogLine = {
  at: string;
  level: LogLevel;
  source: "event" | "analyze" | "policy" | "plan" | "dispatch" | "result" | "approval";
  message: string;
};

export type EvidenceItem = {
  check: ToolId;
  providerRunId: string;
  attempt: number;
  status: "passed" | "failed" | "pending";
  digest?: string;
  recordedAt?: string;
};

export type Run = {
  id: string;
  repositoryId: string;
  prNumber: number;
  title: string;
  branch: string;
  commitSha: string;
  commitMessage: string;
  author: string;
  status: RunStatus;
  policyVersion: number;
  activePlanRevision: number;
  trigger: "pull_request" | "demo";
  scenario?: "A" | "B" | "C";
  execution: "live" | "recorded" | "sample";
  startedAt: string;
  startedAgo: string;
  duration: string;
  environment: "preview";
  previewUrl?: string;
  blockedReason?: string;
  supersededBy?: string;
  budget: { revisions: number; modelCalls: number; minutes: number };
  nodes: PlanNode[];
  revisions: PlanRevision[];
  checks: PolicyCheck[];
  log: LogLine[];
  evidence: EvidenceItem[];
  approval?: { actor: string; decision: "approved" | "rejected"; at: string };
};

export type PolicyVersion = {
  version: number;
  createdBy: string;
  createdAt: string;
  active: boolean;
  requiredChecks: ToolId[];
  conditions: { when: string; require: ToolId[] }[];
  approvalRole: "maintainer";
  limits: {
    maxExecutionMinutes: number;
    maxPlanRevisions: number;
    maxTransientRetriesPerNode: number;
    maxModelCalls: number;
  };
};

export type AuditEvent = {
  id: string;
  at: string;
  runId: string;
  actorType: "system" | "agent" | "user" | "provider";
  actor: string;
  action: string;
  outcome: "permitted" | "denied" | "recorded";
  evidenceRef?: string;
};

export type Tool = {
  id: ToolId;
  input: string;
  evidence: string;
  workflow: string;
  pinnedRef: string;
  enabled: boolean;
};

export type Preview = {
  id: string;
  runId: string;
  commitSha: string;
  url: string;
  health: "healthy" | "unhealthy" | "pending";
  provenance: "verified" | "mismatch" | "pending";
  createdAgo: string;
  expiresIn: string;
};

export type Integration = {
  id: string;
  name: string;
  purpose: string;
  status: "connected" | "not_connected" | "needs_attention";
  detail: string;
};
