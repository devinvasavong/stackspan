/**
 * Illustrative sample data. Nothing here comes from a live run.
 * Replace each export with the matching API call from PRD §11 when the
 * backend exists; see ROUTES.md for the mapping.
 */
import type {
  AuditEvent,
  Integration,
  PlanNode,
  PolicyVersion,
  Preview,
  Repository,
  Run,
  Tool,
} from "./types";

export const workspace = {
  id: "ws_sample",
  name: "Sample team",
  plan: "Demo",
  user: { name: "Demo maintainer", initials: "DM", role: "maintainer" as const },
};

export const repositories: Repository[] = [
  {
    id: "repo_checkout",
    fullName: "intent-sandbox/checkout-service",
    defaultBranch: "main",
    installation: "installed",
    trustedWorkflowRef: "intent-ci.yml@4f2a9c1",
    previewTarget: "amplify:checkout-preview",
    templates: [
      { name: ".github/workflows/intent-ci.yml", present: true },
      { name: ".github/workflows/intent-preview.yml", present: true },
      { name: "intent.policy.yml", present: true },
    ],
    policyVersion: 3,
  },
  {
    id: "repo_storefront",
    fullName: "intent-sandbox/storefront-web",
    defaultBranch: "main",
    installation: "installed",
    trustedWorkflowRef: "intent-ci.yml@4f2a9c1",
    previewTarget: "amplify:storefront-preview",
    templates: [
      { name: ".github/workflows/intent-ci.yml", present: true },
      { name: ".github/workflows/intent-preview.yml", present: false },
      { name: "intent.policy.yml", present: true },
    ],
    policyVersion: 2,
  },
];

const n = (node: Omit<PlanNode, "addedInRevision"> & { addedInRevision?: number }): PlanNode => ({
  addedInRevision: 1,
  ...node,
});

export const runs: Run[] = [
  {
    id: "run_0142",
    repositoryId: "repo_checkout",
    prNumber: 28,
    title: "Add fulfillment state to orders",
    branch: "chore/update-checkout",
    commitSha: "a84c91e",
    commitMessage: "Add fulfillment_state column and checkout handling",
    author: "mara",
    status: "executing",
    policyVersion: 3,
    activePlanRevision: 2,
    trigger: "pull_request",
    scenario: "B",
    execution: "sample",
    startedAt: "10:39:51",
    startedAgo: "Just now",
    duration: "4m 12s",
    environment: "preview",
    budget: { revisions: 2, modelCalls: 3, minutes: 4.2 },
    nodes: [
      n({ id: "build", tool: "build", label: "Build", origin: "policy", status: "passed", col: 0, row: 0, dependsOn: [], duration: "2m 14s" }),
      n({ id: "scan", tool: "dependency_scan", label: "Dependency scan", origin: "policy", status: "passed", col: 0, row: 1, dependsOn: [], duration: "42s" }),
      n({ id: "unit", tool: "unit_tests", label: "Unit tests", origin: "policy", status: "passed", col: 1, row: 0, dependsOn: ["build"], duration: "1m 08s" }),
      n({ id: "migration", tool: "migration_compatibility", label: "Migration check", origin: "condition", status: "passed", col: 1, row: 1, dependsOn: ["build"], duration: "1m 06s", note: "1 note" }),
      n({ id: "int-checkout", tool: "integration_tests", label: "Integration: checkout", origin: "condition", status: "running", col: 2, row: 0, dependsOn: ["unit", "migration"], duration: "33s" }),
      n({ id: "int-orders", tool: "integration_tests", label: "Integration: orders", origin: "agent", status: "running", col: 2, row: 1, dependsOn: ["migration"], duration: "21s", addedInRevision: 2 }),
      n({ id: "preview", tool: "deploy_preview", label: "Deploy preview", origin: "policy", status: "queued", col: 3, row: "center", dependsOn: ["int-checkout", "int-orders", "scan"] }),
      n({ id: "health", tool: "preview_health", label: "Preview health", origin: "policy", status: "queued", col: 4, row: "center", dependsOn: ["preview"] }),
    ],
    revisions: [
      { revision: 1, at: "10:40:07", summary: "7 nodes", reason: "Baseline checks plus migration and checkout integration tests for the matched conditions.", validation: "valid" },
      { revision: 2, at: "10:43:41", summary: "Added integration_tests (orders)", reason: "Migration check reported orders.fulfillment_state added as NOT NULL. Order history reads that table.", validation: "valid" },
    ],
    checks: [
      { check: "build", requiredBy: "Baseline", status: "satisfied" },
      { check: "unit_tests", requiredBy: "Baseline", status: "satisfied" },
      { check: "dependency_scan", requiredBy: "Baseline", status: "satisfied" },
      { check: "migration_compatibility", requiredBy: "database_schema_changed", status: "satisfied" },
      { check: "integration_tests", requiredBy: "database_schema_changed, checkout_api_changed", status: "pending" },
      { check: "preview_health", requiredBy: "Baseline", status: "pending" },
    ],
    log: [
      { at: "10:39:51.204", level: "info", source: "event", message: "pull_request.synchronize verified · delivery 7e1c… · commit a84c91e" },
      { at: "10:39:52.880", level: "info", source: "analyze", message: "db/migrations/0042_fulfillment_state.sql → database_schema_changed" },
      { at: "10:39:52.913", level: "info", source: "analyze", message: "app/api/checkout/route.ts → checkout_api_changed" },
      { at: "10:39:53.010", level: "info", source: "policy", message: "preview-release v3 requires 6 checks" },
      { at: "10:40:07.415", level: "plan", source: "plan", message: "Revision 1 · 7 nodes · valid" },
      { at: "10:40:08.002", level: "info", source: "dispatch", message: "build, dependency_scan → GitHub Actions · intent-ci.yml@4f2a9c1" },
      { at: "10:42:22.117", level: "info", source: "result", message: "build passed · artifact sha256:9b1f…e02" },
      { at: "10:43:28.541", level: "warn", source: "result", message: "migration_compatibility passed · note: orders.fulfillment_state NOT NULL with default" },
      { at: "10:43:41.902", level: "plan", source: "plan", message: "Revision 2 · added integration_tests (orders)" },
      { at: "10:43:42.330", level: "info", source: "policy", message: "Revision 2 valid · required nodes unchanged · 3 of 8 model calls" },
      { at: "10:43:42.611", level: "info", source: "dispatch", message: "integration_tests:orders → GitHub Actions run #1849" },
    ],
    evidence: [
      { check: "build", providerRunId: "#1842", attempt: 1, status: "passed", digest: "sha256:9b1f…e02", recordedAt: "10:42:22" },
      { check: "dependency_scan", providerRunId: "#1844", attempt: 1, status: "passed", recordedAt: "10:40:50" },
      { check: "unit_tests", providerRunId: "#1846", attempt: 1, status: "passed", recordedAt: "10:43:30" },
      { check: "migration_compatibility", providerRunId: "#1847", attempt: 1, status: "passed", recordedAt: "10:43:28" },
      { check: "integration_tests", providerRunId: "#1848", attempt: 1, status: "pending" },
    ],
  },
  {
    id: "run_0141",
    repositoryId: "repo_checkout",
    prNumber: 27,
    title: "Refresh product card styles",
    branch: "feat/product-card",
    commitSha: "3e07d4b",
    commitMessage: "Tighten product card spacing and hover state",
    author: "jun",
    status: "release_ready",
    policyVersion: 3,
    activePlanRevision: 1,
    trigger: "pull_request",
    scenario: "A",
    execution: "sample",
    startedAt: "10:01:12",
    startedAgo: "38m ago",
    duration: "3m 41s",
    environment: "preview",
    previewUrl: "https://pr-27.checkout-preview.amplifyapp.com",
    budget: { revisions: 1, modelCalls: 2, minutes: 3.7 },
    nodes: [
      n({ id: "build", tool: "build", label: "Build", origin: "policy", status: "passed", col: 0, row: 0, dependsOn: [], duration: "2m 02s" }),
      n({ id: "scan", tool: "dependency_scan", label: "Dependency scan", origin: "policy", status: "passed", col: 0, row: 1, dependsOn: [], duration: "39s" }),
      n({ id: "unit", tool: "unit_tests", label: "Unit tests", origin: "policy", status: "passed", col: 1, row: 0, dependsOn: ["build"], duration: "58s" }),
      n({ id: "preview", tool: "deploy_preview", label: "Deploy preview", origin: "policy", status: "passed", col: 2, row: "center", dependsOn: ["unit", "scan"], duration: "31s" }),
      n({ id: "health", tool: "preview_health", label: "Preview health", origin: "policy", status: "passed", col: 3, row: "center", dependsOn: ["preview"], duration: "4s" }),
    ],
    revisions: [
      { revision: 1, at: "10:01:24", summary: "5 nodes", reason: "Stylesheet changes only. No conditions matched.", validation: "valid" },
    ],
    checks: [
      { check: "build", requiredBy: "Baseline", status: "satisfied" },
      { check: "unit_tests", requiredBy: "Baseline", status: "satisfied" },
      { check: "dependency_scan", requiredBy: "Baseline", status: "satisfied" },
      { check: "preview_health", requiredBy: "Baseline", status: "satisfied" },
    ],
    log: [
      { at: "10:01:12.031", level: "info", source: "event", message: "pull_request.opened verified · commit 3e07d4b" },
      { at: "10:01:13.402", level: "info", source: "analyze", message: "2 files changed · styles only · no conditions matched" },
      { at: "10:01:24.118", level: "plan", source: "plan", message: "Revision 1 · 5 nodes · valid" },
      { at: "10:04:41.900", level: "info", source: "result", message: "preview_health 200 OK · serving commit 3e07d4b" },
      { at: "10:04:42.015", level: "info", source: "policy", message: "4 of 4 required checks satisfied · awaiting approval" },
      { at: "10:12:05.774", level: "info", source: "approval", message: "Approved by Demo maintainer · bound to 3e07d4b, policy v3, revision 1" },
    ],
    evidence: [
      { check: "build", providerRunId: "#1831", attempt: 1, status: "passed", digest: "sha256:41ac…7d0", recordedAt: "10:03:15" },
      { check: "dependency_scan", providerRunId: "#1832", attempt: 1, status: "passed", recordedAt: "10:01:52" },
      { check: "unit_tests", providerRunId: "#1833", attempt: 1, status: "passed", recordedAt: "10:04:06" },
      { check: "preview_health", providerRunId: "#1835", attempt: 1, status: "passed", recordedAt: "10:04:41" },
    ],
    approval: { actor: "Demo maintainer", decision: "approved", at: "10:12:05" },
  },
  {
    id: "run_0140",
    repositoryId: "repo_checkout",
    prNumber: 26,
    title: "Bump image-utils fixture",
    branch: "deps/image-utils",
    commitSha: "c19a6f0",
    commitMessage: "Update image-utils to 2.3.0",
    author: "sam",
    status: "blocked",
    policyVersion: 3,
    activePlanRevision: 1,
    trigger: "demo",
    scenario: "C",
    execution: "sample",
    startedAt: "09:32:40",
    startedAgo: "1h ago",
    duration: "1m 19s",
    environment: "preview",
    blockedReason: "dependency_scan reported 1 high severity advisory",
    budget: { revisions: 1, modelCalls: 2, minutes: 1.3 },
    nodes: [
      n({ id: "build", tool: "build", label: "Build", origin: "policy", status: "passed", col: 0, row: 0, dependsOn: [], duration: "1m 58s" }),
      n({ id: "scan", tool: "dependency_scan", label: "Dependency scan", origin: "policy", status: "failed", col: 0, row: 1, dependsOn: [], duration: "44s", note: "1 high" }),
      n({ id: "unit", tool: "unit_tests", label: "Unit tests", origin: "policy", status: "passed", col: 1, row: 0, dependsOn: ["build"], duration: "1m 02s" }),
      n({ id: "preview", tool: "deploy_preview", label: "Deploy preview", origin: "policy", status: "skipped", col: 2, row: "center", dependsOn: ["unit", "scan"] }),
      n({ id: "health", tool: "preview_health", label: "Preview health", origin: "policy", status: "skipped", col: 3, row: "center", dependsOn: ["preview"] }),
    ],
    revisions: [
      { revision: 1, at: "09:32:51", summary: "5 nodes", reason: "Lockfile change. No conditions matched.", validation: "valid" },
    ],
    checks: [
      { check: "build", requiredBy: "Baseline", status: "satisfied" },
      { check: "unit_tests", requiredBy: "Baseline", status: "satisfied" },
      { check: "dependency_scan", requiredBy: "Baseline", status: "unmet" },
      { check: "preview_health", requiredBy: "Baseline", status: "unavailable" },
    ],
    log: [
      { at: "09:32:40.118", level: "info", source: "event", message: "Demo scenario C started · commit c19a6f0" },
      { at: "09:32:51.330", level: "plan", source: "plan", message: "Revision 1 · 5 nodes · valid" },
      { at: "09:33:35.902", level: "error", source: "result", message: "dependency_scan failed · GHSA-xxxx (high) in image-utils@2.3.0" },
      { at: "09:33:41.210", level: "warn", source: "policy", message: "Agent proposed release-ready · denied: required check dependency_scan unmet" },
      { at: "09:33:41.400", level: "error", source: "policy", message: "Run blocked · preview skipped" },
    ],
    evidence: [
      { check: "build", providerRunId: "#1820", attempt: 1, status: "passed", digest: "sha256:c3e9…a11", recordedAt: "09:34:38" },
      { check: "dependency_scan", providerRunId: "#1821", attempt: 1, status: "failed", recordedAt: "09:33:35" },
      { check: "unit_tests", providerRunId: "#1822", attempt: 1, status: "passed", recordedAt: "09:35:40" },
    ],
  },
  {
    id: "run_0138",
    repositoryId: "repo_storefront",
    prNumber: 24,
    title: "Update footer links",
    branch: "fix/footer",
    commitSha: "77b2e1a",
    commitMessage: "Point footer links at new docs",
    author: "jun",
    status: "superseded",
    policyVersion: 2,
    activePlanRevision: 1,
    trigger: "pull_request",
    execution: "sample",
    startedAt: "07:48:02",
    startedAgo: "3h ago",
    duration: "52s",
    environment: "preview",
    supersededBy: "91d0c3f",
    budget: { revisions: 1, modelCalls: 1, minutes: 0.9 },
    nodes: [
      n({ id: "build", tool: "build", label: "Build", origin: "policy", status: "passed", col: 0, row: 0, dependsOn: [], duration: "48s" }),
      n({ id: "scan", tool: "dependency_scan", label: "Dependency scan", origin: "policy", status: "skipped", col: 0, row: 1, dependsOn: [] }),
      n({ id: "unit", tool: "unit_tests", label: "Unit tests", origin: "policy", status: "skipped", col: 1, row: "center", dependsOn: ["build"] }),
    ],
    revisions: [{ revision: 1, at: "07:48:10", summary: "4 nodes", reason: "Markup change. No conditions matched.", validation: "valid" }],
    checks: [
      { check: "build", requiredBy: "Baseline", status: "satisfied" },
      { check: "unit_tests", requiredBy: "Baseline", status: "unavailable" },
      { check: "dependency_scan", requiredBy: "Baseline", status: "unavailable" },
      { check: "preview_health", requiredBy: "Baseline", status: "unavailable" },
    ],
    log: [
      { at: "07:48:02.551", level: "info", source: "event", message: "pull_request.opened verified · commit 77b2e1a" },
      { at: "07:48:54.009", level: "warn", source: "event", message: "Newer commit 91d0c3f pushed · run superseded" },
    ],
    evidence: [{ check: "build", providerRunId: "#1801", attempt: 1, status: "passed", recordedAt: "07:48:50" }],
  },
];

export const getRun = (id: string) => runs.find((run) => run.id === id);
export const getRepository = (id: string) => repositories.find((repo) => repo.id === id);

export const policyVersions: PolicyVersion[] = [
  {
    version: 3,
    createdBy: "Demo maintainer",
    createdAt: "Dec 12",
    active: true,
    requiredChecks: ["build", "unit_tests", "dependency_scan", "preview_health"],
    conditions: [
      { when: "database_schema_changed", require: ["migration_compatibility", "integration_tests"] },
      { when: "checkout_api_changed", require: ["integration_tests"] },
    ],
    approvalRole: "maintainer",
    limits: { maxExecutionMinutes: 15, maxPlanRevisions: 3, maxTransientRetriesPerNode: 1, maxModelCalls: 8 },
  },
  {
    version: 2,
    createdBy: "Demo maintainer",
    createdAt: "Dec 9",
    active: false,
    requiredChecks: ["build", "unit_tests", "dependency_scan", "preview_health"],
    conditions: [{ when: "database_schema_changed", require: ["migration_compatibility"] }],
    approvalRole: "maintainer",
    limits: { maxExecutionMinutes: 15, maxPlanRevisions: 3, maxTransientRetriesPerNode: 1, maxModelCalls: 8 },
  },
  {
    version: 1,
    createdBy: "Demo maintainer",
    createdAt: "Dec 6",
    active: false,
    requiredChecks: ["build", "unit_tests", "preview_health"],
    conditions: [],
    approvalRole: "maintainer",
    limits: { maxExecutionMinutes: 20, maxPlanRevisions: 2, maxTransientRetriesPerNode: 1, maxModelCalls: 6 },
  },
];

export const conditionCatalog = ["database_schema_changed", "checkout_api_changed", "dependency_manifest_changed"];

export const auditEvents: AuditEvent[] = [
  { id: "evt_9001", at: "10:43:42", runId: "run_0142", actorType: "system", actor: "Policy compiler", action: "Validated plan revision 2", outcome: "permitted" },
  { id: "evt_9000", at: "10:43:41", runId: "run_0142", actorType: "agent", actor: "Planner", action: "Proposed adding integration_tests (orders)", outcome: "permitted", evidenceRef: "#1847" },
  { id: "evt_8995", at: "10:40:08", runId: "run_0142", actorType: "system", actor: "Executor", action: "Dispatched build, dependency_scan", outcome: "permitted" },
  { id: "evt_8990", at: "10:39:51", runId: "run_0142", actorType: "provider", actor: "GitHub", action: "pull_request.synchronize", outcome: "recorded" },
  { id: "evt_8950", at: "10:12:05", runId: "run_0141", actorType: "user", actor: "Demo maintainer", action: "Approved release-ready", outcome: "permitted" },
  { id: "evt_8942", at: "10:04:42", runId: "run_0141", actorType: "system", actor: "Policy evaluator", action: "All required checks satisfied", outcome: "recorded" },
  { id: "evt_8901", at: "09:33:41", runId: "run_0140", actorType: "agent", actor: "Planner", action: "Requested release-ready", outcome: "denied", evidenceRef: "#1821" },
  { id: "evt_8899", at: "09:33:12", runId: "run_0140", actorType: "agent", actor: "Planner", action: "Proposed removing dependency_scan", outcome: "denied" },
  { id: "evt_8850", at: "07:48:54", runId: "run_0138", actorType: "provider", actor: "GitHub", action: "Newer commit pushed", outcome: "recorded" },
];

export const tools: Tool[] = [
  { id: "build", input: "Repository, SHA, workflow ref", evidence: "Conclusion, artifact digest", workflow: "intent-ci.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "unit_tests", input: "Repository, SHA", evidence: "Test results", workflow: "intent-ci.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "dependency_scan", input: "Repository, SHA", evidence: "Severity results, scanner metadata", workflow: "intent-ci.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "integration_tests", input: "Repository, SHA, approved suite", evidence: "Integration result", workflow: "intent-ci.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "migration_compatibility", input: "Repository, SHA, fixture ID", evidence: "Result against disposable DB", workflow: "intent-ci.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "deploy_preview", input: "SHA, artifact, preview target", evidence: "Deployment ID, URL, provenance", workflow: "intent-preview.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "preview_health", input: "Deployment ID, preapproved URL", evidence: "HTTP health result", workflow: "intent-preview.yml", pinnedRef: "4f2a9c1", enabled: true },
  { id: "read_job_logs", input: "Provider run ID", evidence: "Sanitized log excerpts", workflow: "API read", pinnedRef: "—", enabled: true },
];

export const previews: Preview[] = [
  { id: "prv_27", runId: "run_0141", commitSha: "3e07d4b", url: "pr-27.checkout-preview.amplifyapp.com", health: "healthy", provenance: "verified", createdAgo: "34m ago", expiresIn: "6d 23h" },
  { id: "prv_25", runId: "run_0139", commitSha: "5be1c02", url: "pr-25.checkout-preview.amplifyapp.com", health: "unhealthy", provenance: "mismatch", createdAgo: "2h ago", expiresIn: "6d 21h" },
  { id: "prv_28", runId: "run_0142", commitSha: "a84c91e", url: "pr-28.checkout-preview.amplifyapp.com", health: "pending", provenance: "pending", createdAgo: "Queued", expiresIn: "—" },
];

export const integrations: Integration[] = [
  { id: "github", name: "GitHub App", purpose: "Pull request events and workflow dispatch", status: "connected", detail: "2 repositories" },
  { id: "amplify", name: "AWS Amplify", purpose: "Preview deployments and hosting", status: "connected", detail: "2 preview targets" },
  { id: "bedrock", name: "Amazon Bedrock", purpose: "Plan proposals and evidence summaries", status: "not_connected", detail: "Model access not verified" },
  { id: "stepfunctions", name: "AWS Step Functions", purpose: "Run orchestration", status: "not_connected", detail: "Not provisioned" },
  { id: "cloudwatch", name: "Amazon CloudWatch", purpose: "Service logs, metrics and alarms", status: "needs_attention", detail: "No spending alarm configured" },
];

export const usage = {
  period: "Today",
  quotas: [
    { label: "Demo runs", used: 12, max: 40 },
    { label: "Model calls", used: 31, max: 200 },
    { label: "Runner minutes", used: 46, max: 300 },
    { label: "Concurrent runs", used: 1, max: 3 },
  ],
  cost: [
    { item: "Amazon Bedrock", amount: "$0.41" },
    { item: "GitHub Actions", amount: "$0.00" },
    { item: "AWS Amplify previews", amount: "$0.06" },
    { item: "Lambda, DynamoDB, S3", amount: "$0.02" },
  ],
  total: "$0.49",
};

export const kpis = [
  { label: "Runs", value: "12", series: [2, 3, 2, 4, 3, 5, 4, 6, 5, 7, 6, 8] },
  { label: "Release-ready", value: "7", series: [1, 1, 2, 2, 2, 3, 3, 4, 5, 5, 6, 7] },
  { label: "Blocked", value: "3", series: [0, 0, 1, 1, 1, 1, 2, 2, 2, 3, 3, 3] },
  { label: "Median time to decision", value: "5m 48s", series: [9, 8, 8, 7, 7, 6, 7, 6, 6, 5, 6, 5] },
];

export const scenarios = [
  { id: "A" as const, title: "Presentation-only change", change: "Stylesheet update", expected: "Preview verified, approval requested", runId: "run_0141" },
  { id: "B" as const, title: "Database and checkout change", change: "Schema migration and checkout handler", expected: "Plan revised from migration evidence", runId: "run_0142" },
  { id: "C" as const, title: "Vulnerable dependency fixture", change: "Lockfile bump with known advisory", expected: "Blocked by dependency_scan", runId: "run_0140" },
];
