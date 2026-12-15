# Stackspan — Product Requirements Document

**Working title:** Stackspan (not a cleared brand name)  
**Product:** Agentic continuous integration and delivery control plane  
**Version:** 1.0 — Hackathon MVP  
**Date:** December 14, 2026  
**Owner:** Devin Vasavong  
**Target submission:** AWS Amplify Your Ideas — January 15, 2027  
**Category:** Workplace efficiency

## 1. Executive summary

Stackspan is an agentic software delivery platform that replaces manually specifying the sequence of every pipeline with defining the objectives and constraints of a release. It integrates with an existing execution provider rather than replacing it.

For each pull request, Stackspan analyzes the code change and repository context, proposes an execution graph, dispatches approved jobs, observes their outcomes, and adapts the plan within a deterministic release policy. A release advances only when required evidence is present and applicable approvals are satisfied.

**One-line pitch:** Define what a safe release means; Stackspan works out how to get there.

The hackathon MVP supports GitHub-hosted Node.js/Next.js repositories, one preview deployment provider (AWS Amplify), and a bounded catalog of GitHub Actions workflows. It demonstrates real execution and adaptive planning without permitting arbitrary autonomous production changes.

## 2. Problem statement

Conventional pipelines require developers to encode sequences of commands, triggers, conditions, dependencies, environment-specific behavior and failure handling. As systems evolve, these workflows become expensive to maintain. Static pipelines can execute irrelevant steps, while overly narrow ones may miss important change-specific validation. Failures also interrupt developers, who must gather context and decide what to do next.

AI coding agents may accelerate code creation but leave teams with more changes to validate. Small engineering teams need a delivery process that adapts to what changed while preserving control over release safety.

### Jobs to be done

- When I submit a change, determine which additional validations are appropriate without making me edit workflow YAML for every change.
- When a validation fails, explain what happened using actual execution evidence and identify an authorized next action.
- When I release software, demonstrate that the applicable requirements were satisfied before advancing.
- When I audit a deployment, reconstruct exactly what the agent requested, what actually happened, and why the policy allowed or blocked it.

### Hypotheses (not yet validated)

- Small teams will value fewer manual pipeline adjustments and less time spent investigating failures.
- Change-aware optional checks can reduce unnecessary execution without weakening mandatory gates.
- Evidence-backed decisions and human approval will improve trust compared with unconstrained agent-driven deployment.

## 3. Target audience

| Persona                           | Needs                                                     | MVP relevance         |
| --------------------------------- | --------------------------------------------------------- | --------------------- |
| Small-team software engineer      | Fast feedback and minimal pipeline maintenance            | Primary user          |
| Tech lead / repository maintainer | Enforce release policies, review exceptions and approvals | Primary administrator |
| Platform engineer                 | Integrations, reusable tool catalog, cross-project policy | Future customer       |
| Hackathon judge                   | Try the complete workflow without configuring credentials | Public sandbox user   |

Initial segment: teams of roughly 2–15 engineers shipping JavaScript or TypeScript web applications with GitHub and limited dedicated platform engineering support.

## 4. Market positioning

Existing products already cover important parts of this vision:

| Product          | Publicly documented capability                                                         | Stackspan's proposed emphasis                                                              |
| ---------------- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| GitLab Duo       | Repair failed CI/CD pipelines and suggest changes                                      | Construct and revise a release plan as evidence accumulates                             |
| Harness          | AI-driven delivery and CI failure remediation                                          | Small-team, constrained, intent-first release workflow                                  |
| Dagger           | Agent-friendly, incremental CI execution and reusable typed artifacts                  | Policy-gated release orchestration above existing execution                             |
| AWS DevOps Agent | Production-risk assessment, operational investigation and release testing capabilities | Explicit desired outcomes, visible adaptive execution DAG, and auditable gate decisions |
| Semaphore        | Self-healing CI workflows                                                              | Adaptation before or after failures; independent policy enforcement                     |

The differentiator is a proposed product experience, not a proven market gap or claim of invention. The MVP must show dynamic selection of additional checks, replanning, and independently verified release evidence—not just a chatbot or AI-generated YAML.

## 5. Goals and non-goals

### MVP goals

1. Connect a permitted GitHub sandbox repository.
2. Process PR events and bind each run to a specific commit SHA.
3. Generate and visualize a structured execution plan from code changes and release policy.
4. Dispatch real, allowlisted GitHub Actions and collect their results.
5. Replan at least once based on new execution evidence.
6. Enforce required release checks outside of the model.
7. Deploy a validated preview and expose its health result.
8. Provide auditable human approval and release-readiness decisions.
9. Deliver a public Amplify-hosted sandbox, source repository, demo and article.

### Explicit non-goals

- Building a new CI runner, container runtime, or general-purpose workflow language.
- Replacing GitHub Actions, Jenkins, GitLab CI/CD or AWS CodeBuild.
- Supporting arbitrary repositories, languages, clouds, or deployment types.
- Allowing the model to execute free-form shell commands or write production credentials.
- Automatically merging fixes, editing repository policies, bypassing tests or changing production infrastructure.
- Unrestricted autonomous production deployment; the MVP ends at a verified preview and a human-authorized release-readiness decision.
- Enterprise SSO, paid SaaS billing, multitenant production-grade isolation or cross-repository workflows.
- General-purpose coding assistant or conversational UI as a requirement.

## 6. Product experience

### 6.1 Repository onboarding

1. User opens the application and selects Demo workspace or Connect repository.
2. For a connected workspace, install a GitHub App on an explicitly selected repository.
3. Verify that the repository contains the supported workflow templates and configuration. Show missing prerequisites and remediation instructions.
4. Set the release policy using a form or validated YAML.
5. Configure the isolated preview target.
6. Enable PR event ingestion.

For the hackathon, the public demo uses a preconfigured, disposable repository with no user-owned secrets. Public visitors select prepared scenarios. Any live execution is server-authorized, rate-limited, and budget-capped. A clearly labeled recorded example may be available as a fallback; it must never be presented as live execution.

### 6.2 Release workspace

The primary screen displays:

- Repository, pull request, immutable commit SHA and environment.
- Run status, risk indicators with supporting evidence, and duration.
- Expandable execution graph showing mandatory nodes, agent-selected nodes and dependencies.
- Timeline of planning, tool calls, outcomes, replanning and decisions.
- Job output summaries, links to original logs and evidence freshness.
- Policy checklist with satisfied, unmet, unavailable or pending states.
- Preview link and health-check result, where present.
- Approval request, approve/reject action for authorized maintainers, and final decision.

### 6.3 Policy editor

Maintainers choose supported checks, thresholds, approval requirements, and limits; every edit creates a new immutable policy version. The UI makes required safeguards distinct from optional, agent-selectable checks. Unsupported requirements and invalid references fail validation. Existing runs retain their policy version unless explicitly superseded.

### 6.4 Run history

List recent executions by repository, commit, state, trigger, duration and evidence completeness. Opening an individual execution shows its complete decision and action history. A failed or superseded run remains available for inspection.

## 7. Functional requirements

Priority: P0 = required for submission; P1 = stretch only after P0 is stable; P2 = future.

| ID    | Priority | Requirement             | Acceptance criteria                                                                                                                                                         |
| ----- | -------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| FR-01 | P0       | Repository registration | Authorized GitHub App installation is associated with exactly the permitted repo; missing workflow templates are reported.                                                  |
| FR-02 | P0       | Webhook ingestion       | Authenticate signature; deduplicate deliveries; PR events create a run against exact current SHA; newer commits supersede older approvals.                                  |
| FR-03 | P0       | Change analysis         | Retrieve diff/file metadata within limits; identify relevant files, change types and uncertainty; provide traceable evidence.                                               |
| FR-04 | P0       | Release policy          | Validate against schema; store immutable version; reject unsupported or contradictory rules.                                                                                |
| FR-05 | P0       | Plan generation         | Bedrock emits typed JSON; validator rejects unknown tools, invalid dependencies, missing required gates or excess budgets.                                                  |
| FR-06 | P0       | Execution graph         | Display nodes, edges, mandatory/optional origin, status and plan revisions.                                                                                                 |
| FR-07 | P0       | Job dispatch            | Dispatch only approved workflow identifiers and validated parameters; correlate job to run and commit SHA.                                                                  |
| FR-08 | P0       | Collect results         | Retrieve authenticated workflow conclusions and evidence; unavailable or stale evidence cannot satisfy a gate.                                                              |
| FR-09 | P0       | Adaptive replanning     | At least one scenario adds an authorized check following real tool output; preserve completed results and show reason for the revision.                                     |
| FR-10 | P0       | Failure handling        | Classify failures with evidence; retry only permitted transient failures within limit; otherwise block or request human action.                                             |
| FR-11 | P0       | Policy enforcement      | A deterministic evaluator independently blocks any run with unmet required checks, invalid evidence, or expired approval.                                                   |
| FR-12 | P0       | Preview deployment      | Deploy the verified commit to a constrained Amplify preview target, verify its provenance and HTTP health; capture URL and result.                                          |
| FR-13 | P0       | Approval                | Only authorized maintainers can approve/reject a ready run; approval is bound to commit, policy, plan revision and preview/artifact identity.                               |
| FR-14 | P0       | Release readiness       | Approve produces a release-ready decision and evidence manifest, not an autonomous production deployment. Sandbox scenarios demonstrate approval without production access. |
| FR-15 | P0       | Audit history           | Record requested and permitted actions, timestamps, plan versions, tool outcomes, policy results, actor and approval.                                                       |
| FR-16 | P0       | Public demo             | Visitors can launch or inspect three constrained sample scenarios without GitHub credentials; live/recorded states are clearly distinguished.                               |
| FR-17 | P0       | Operational limits      | Enforce server-side concurrency, execution time, retries, model-call and per-workspace budget limits; show clear exhaustion states.                                         |
| FR-18 | P1       | Repair proposal         | Agent suggests a code or configuration change; optionally opens a draft PR on an isolated branch only with explicit permission.                                             |
| FR-19 | P1       | Notification            | Notify maintainer when approval or manual remediation is required.                                                                                                          |
| FR-20 | P1       | Comparison report       | Compare adaptive execution against a fixed pipeline on the same commits and required safeguards.                                                                            |
| FR-21 | P2       | Production connector    | Deploy a verified immutable artifact using a separate credential and approved deterministic promotion service.                                                              |
| FR-22 | P2       | Additional integrations | GitLab, Azure DevOps, Jenkins, CodeBuild, multiple clouds and user-managed runners.                                                                                         |

## 8. Stackspan and policy model

A release intent is a declarative description of outcomes, not an unrestricted natural-language instruction. The MVP supports a limited, explicitly implemented schema.

Example:

```yaml
version: 1
release:
  environment: preview
  required_checks:
    - build
    - unit_tests
    - dependency_scan
    - preview_health
  conditions:
    - when: database_schema_changed
      require: [migration_compatibility, integration_tests]
    - when: checkout_api_changed
      require: [integration_tests]
  approval:
    required_for: release_ready
    authorized_role: maintainer
  limits:
    max_execution_minutes: 15
    max_plan_revisions: 3
    max_transient_retries_per_node: 1
    max_model_calls: 8
```

Example limits are configurable starting points, not measured cost guarantees.

The deterministic classifier conservatively establishes required conditional checks using supported repository file patterns and evidence. Uncertain classifications must request more evidence, require the broader applicable validation set, or block. The agent may select additional tests but cannot remove mandatory ones. No release based solely on model risk labels or confidence.

### Evidence model

Each check result should include:

- Repository ID, commit SHA and policy version
- Tool ID, workflow run ID, graph node ID and attempt
- Validated result status and timestamp
- Artifact identity or digest where applicable
- Provider URL and bounded, sanitized summary
- Required evidence fields (for example, scanner result and severity threshold)

The policy evaluator obtains evidence from trusted application/provider data, not text asserted by the agent. Required result absent, inconclusive, inconsistent or expired means not satisfied.

### Planning contract

The model produces structured proposals, for example:

```json
{
  "revision": 1,
  "nodes": [
    { "id": "build", "tool": "build", "dependsOn": [] },
    { "id": "unit", "tool": "unit_tests", "dependsOn": ["build"] },
    { "id": "scan", "tool": "dependency_scan", "dependsOn": [] },
    {
      "id": "preview",
      "tool": "deploy_preview",
      "dependsOn": ["build", "unit", "scan"]
    },
    { "id": "health", "tool": "preview_health", "dependsOn": ["preview"] }
  ],
  "summary": "Run baseline checks before creating a preview."
}
```

This is an illustrative proposal, not executable configuration. A plan compiler adds policy-required nodes and dependencies, checks acyclicity and validates parameter types, capability scopes, prerequisites and limits. Deployment must wait for all applicable pre-deployment gates; approval waits for all required checks. Only validated nodes can reach the executor.

## 9. Agent lifecycle

1. **Observe:** receive a verified event; select repository, commit and policy.
2. **Analyze:** load bounded diff, repository manifest and relevant prior execution summaries.
3. **Plan:** request a structured proposal from Bedrock.
4. **Validate:** independently compile policy requirements into a valid bounded graph.
5. **Act:** dispatch ready authorized jobs via the executor.
6. **Observe results:** collect provider-authenticated outcomes and evidence.
7. **Adapt:** request a revised graph when a supported result requires further investigation or optional checks.
8. **Evaluate:** independently check all mandatory results and preview provenance.
9. **Request approval:** if ready, pause for an authorized decision.
10. **Conclude:** record release-ready, rejected, blocked, failed, timed-out or superseded.

Run state machine:

```mermaid
stateDiagram-v2
  [*] --> Queued
  Queued --> Analyzing
  Analyzing --> Planning
  Planning --> Validating
  Validating --> Executing
  Validating --> Blocked
  Executing --> Replanning: new evidence
  Replanning --> Validating
  Executing --> Evaluating: required work completed
  Executing --> Failed: terminal error
  Evaluating --> Blocked: requirements unmet
  Evaluating --> AwaitingApproval: requirements satisfied
  AwaitingApproval --> ReleaseReady: valid approval
  AwaitingApproval --> Rejected
  AwaitingApproval --> Blocked: stale evidence
  ReleaseReady --> [*]
  Rejected --> [*]
  Blocked --> [*]
  Failed --> [*]
```

From any active state, a newer commit, cancellation or execution-limit breach may terminate the run as superseded, cancelled or timed-out. Terminal runs cannot be advanced by stale callbacks.

## 10. Technical architecture

As built. The original proposal used Cognito, Step Functions and a separate planning Lambda; the notes under the table say what changed.

```mermaid
flowchart LR
  dev([Developer]) -->|opens or pushes| PR
  people([Maintainer or demo visitor]) --> UI

  subgraph GitHub
    PR[Pull request]
    GA["GitHub Actions<br/>stackspan-ci.yml · stackspan-preview.yml<br/>always from the default branch"]
  end

  subgraph AWS
    UI["Next.js dashboard<br/>Amplify Hosting"]
    GW[API Gateway HTTP API]
    API["API Lambda<br/>Rust · axum"]
    Q[[SQS work queue]]
    W["Worker Lambda<br/>same binary"]
    DDB[("DynamoDB<br/>runs · policies · audit · limits")]
    S3[("S3 evidence bucket<br/>approved manifests, write-once")]
    BR["Amazon Bedrock<br/>Converse API"]
    SM[Secrets Manager]
    PV["Amplify preview app<br/>separate from the dashboard"]
  end

  CORE{{"stackspan-core, in process<br/>policy · plan compiler · replanning · release gate"}}

  PR -->|"signed webhooks:<br/>pull_request, workflow_run"| GW
  UI -->|/api proxy| GW --> API
  API -->|plan, dispatch, collect| Q --> W
  API --> DDB
  W --> DDB
  W -->|plan proposal| BR
  API -.->|every decision| CORE
  W -.->|every decision| CORE
  W -->|"workflow_dispatch of fixed workflows,<br/>reads results and artifacts"| GA
  GA -->|GitHub OIDC role| PV
  API -->|on approval| S3
  SM -.->|"GitHub App key, webhook secret"| API
```

| Layer          | Technology                                                 | Responsibility                                          |
| -------------- | ---------------------------------------------------------- | ------------------------------------------------------- |
| Frontend       | Next.js, TypeScript, style framework of choice             | Dashboard, graph, run history and policy                |
| Hosting        | AWS Amplify                                                | Public web application, preview integration             |
| Authentication | GitHub App user authorization + signed session cookie      | User identity and scoped repository integration         |
| Event intake   | API Gateway + Lambda                                       | Signature verification, deduplication, validation       |
| Orchestration  | Amazon SQS + worker Lambda, DynamoDB conditional writes    | Durable waits, retries, bounded state transitions       |
| Planning       | Amazon Bedrock (Converse API), called from the worker      | Structured execution proposals                          |
| Policy         | Deterministic Rust crate (`stackspan-core`)                | Baselines, conditions, constraints, approval validation |
| Tool execution | GitHub Actions                                             | Build, test, scan, migration test, isolated preview     |
| State          | DynamoDB                                                   | Run, node, policy and approval metadata                 |
| Evidence       | S3, plus each run's DynamoDB record                        | Write-once approved manifests; check evidence per run   |
| Secrets        | AWS Secrets Manager                                        | GitHub App key, webhook secret                          |
| Observability  | CloudWatch                                                 | Structured service logs, metrics and alarms             |

Use the current AWS Agent Toolkit Amplify skill during development, preserve proof as required by the event, and confirm Amplify free-tier deployment and preview API compatibility early. Exact AWS service availability, quota, pricing and model access must be validated at implementation time.

What changed from the proposal: Cognito was dropped because every user is a GitHub repository maintainer, so the GitHub App's user authorization identifies them and limits them to one repository. Step Functions was replaced by the DynamoDB-backed worker fallback described below. Planning runs in the worker instead of its own Lambda.

For a simpler initial implementation, keep planner and policy in one backend repository while preserving independent deterministic authorization boundaries. If Step Functions complexity threatens schedule, replace it for MVP with a durable DynamoDB-backed worker/state machine without weakening idempotency, timeout or audit requirements.

### Execution tool catalog

| Tool                    | Input                                    | Output / gate evidence                            |
| ----------------------- | ---------------------------------------- | ------------------------------------------------- |
| build                   | Repository, SHA, workflow reference      | Build conclusion and artifact identity            |
| unit_tests              | Repository, SHA                          | Test results                                      |
| dependency_scan         | Repository, SHA                          | Severity results and scanner metadata             |
| integration_tests       | Repository, SHA, approved suite          | Integration result                                |
| migration_compatibility | Repository, SHA, fixture identifier      | Migration validation result against disposable DB |
| deploy_preview          | SHA, verified artifact/preview target ID | Preview deployment ID, URL, provenance            |
| preview_health          | Deployment ID, preapproved URL           | HTTP health result                                |
| read_job_logs           | Provider run ID associated with run      | Sanitized log excerpts                            |

The executor uses a fixed catalog and validated arguments. The agent cannot introduce a tool, select an arbitrary workflow path, change credentials, or access an arbitrary URL. Ensure reusable workflow definitions are maintainer-controlled and pinned to a trusted revision.

## 11. API outline

| Method | Route                      | Purpose                                          |
| ------ | -------------------------- | ------------------------------------------------ |
| POST   | /webhooks/github           | Verify and ingest provider events                |
| GET    | /repositories              | List authorized repositories                     |
| POST   | /repositories              | Register a permitted repository                  |
| GET    | /repositories/:id/policies | Retrieve policy versions                         |
| POST   | /repositories/:id/policies | Validate and save a new version                  |
| GET    | /runs                      | List scoped execution history                    |
| GET    | /runs/:id                  | Retrieve current state and plan                  |
| GET    | /runs/:id/events           | Retrieve paginated, ordered timeline             |
| POST   | /runs/:id/cancel           | Request cancellation                             |
| POST   | /runs/:id/approval         | Submit approve/reject with revision precondition |
| POST   | /demo/runs                 | Trigger allowlisted demo scenario                |
| GET    | /demo/runs/:id             | Retrieve sanitized public demo execution         |

All private routes enforce user and repository authorization server-side. Approval and run mutations use conditional version checks. Webhook events are authenticated and deduplicated. No public route accepts an arbitrary repository URL or free-form deployment parameters.

## 12. Data model

| Entity         | Key fields                                                                                                 |
| -------------- | ---------------------------------------------------------------------------------------------------------- |
| Workspace      | id, owner, type, rate/budget limits                                                                        |
| Repository     | id, workspaceId, providerInstallationId, fullName, trustedWorkflowRef, previewTarget                       |
| ReleasePolicy  | id, repositoryId, version, schema, createdBy, createdAt                                                    |
| Run            | id, repositoryId, prNumber, commitSha, policyVersion, status, activePlanRevision, budget usage, timestamps |
| PlanRevision   | runId, revision, graph, structured rationale, evidence references, validation result                       |
| JobAttempt     | runId, nodeId, attempt, providerRunId, status, timestamps, evidence                                        |
| Approval       | runId, actorId, commitSha, planRevision, policyVersion, artifactId, decision, timestamp                    |
| AuditEvent     | runId, eventId, actorType, action, outcome, evidenceRef, timestamp                                         |
| WebhookReceipt | deliveryId, receivedAt, expiration                                                                         |

MVP may use a single DynamoDB table with scoped partition keys or several logical tables. Design access patterns for run-by-ID, repository run history, and ordered audit events; do not store long logs in the run item. Apply retention to transient demo records and protect evidence from unauthorized reads or writes.

## 13. Safety, security and reliability

- **Least privilege:** GitHub App installation scoped to selected repository; separate read, dispatch and approval permissions as appropriate; short-lived credentials.
- **Untrusted input:** Repository code, diffs, logs and issue text are data, not operational instructions; isolate them from system/policy instructions. Treat prompt injection as expected.
- **Independent enforcement:** Validate every model action against authorization, policy, schema, run state, and execution limits. Never rely on model safety judgment alone.
- **Runner isolation:** Execute untrusted PR code in isolated ephemeral runner contexts without production credentials, protected network access, or sensitive repository secrets. Never run untrusted PR code with elevated pull_request_target permissions.
- **Trusted workflows:** Pin trusted tool wrappers; attacker-controlled code must not alter the release gate or submit fabricated success manifests. Where evidence is derived from untrusted execution, make that limitation explicit.
- **Evidence integrity:** Verify provider identity, job metadata and SHA; capture artifact identity; approval invalidation on plan, artifact, commit or policy change.
- **Preview boundaries:** Only preconfigured targets and URLs; disposable test data; no user or production data; no arbitrary outbound health-check URLs.
- **No arbitrary execution:** No model-provided shell scripts, unrestricted network calls, runner credentials, production deployments or policy changes.
- **Resource limits:** Bounded graph size, model tokens, retries, execution time, log size, queue depth and concurrent runs. Rate-limit demo endpoints, add spending alarms and a hard service-side admission cutoff.
- **Reliability:** Idempotency for webhook events and dispatches, conditional state updates, provider run reconciliation and bounded retries with backoff; stale callbacks ignored.
- **Observability:** Correlation IDs across run, graph revision and provider jobs; sanitized errors; no credentials or secrets in UI/logs.
- **Data retention:** Proposed demo log retention of 7 days; private workspace retention configurable in future. Delete temporary previews/resources on expiry or explicit cleanup.
- **Graceful degradation:** If the model is unavailable, show a deterministic baseline only if permitted by policy; do not represent it as agent-generated. If required evidence or policy service is unavailable, block release.

## 14. Nonfunctional requirements and targets

| Area           | MVP target / verification                                                                                                           |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| UI             | Responsive desktop and mobile layout; accessible labels, keyboard controls and meaningful status text                               |
| Responsiveness | Initial run status visible within 5 seconds of accepted event; planner response target within 30 seconds when provider is available |
| Correctness    | Zero unauthorized release-ready decisions in the planned negative test suite                                                        |
| Traceability   | Every dispatched node linked to run, commit SHA, plan revision, approved tool and outcome                                           |
| Resilience     | Duplicate webhook, out-of-order callback and timeout tests pass                                                                     |
| Isolation      | Public sandbox cannot access private workspace data, arbitrary repo or credentials                                                  |
| Cost           | Measure actual demo-run cost; maximum per-demo run and daily quota explicitly configured before public launch                       |
| Availability   | Public app and sandbox or clearly labeled fallback available during judging                                                         |
| Documentation  | New developer can understand the architecture, reproduce sample scenarios and configure required services using README              |

These are engineering targets for the hackathon, not guarantees or already demonstrated results.

## 15. Hackathon demonstration

Use a sample Next.js storefront repository and fixture database. Demonstrate three prepared code-change scenarios, all evaluated under the same policy.

| Scenario                                | Actual change and expected agent behavior                                                                                                                                                                                                            | Expected outcome                                                                           |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| A — Presentation-only change            | CSS update; baseline + optional visual check, without irrelevant extra integration suite when policy permits                                                                                                                                         | Verified preview; approval requested                                                       |
| B — Database / checkout change          | Schema or checkout change; mandatory migration/integration checks plus an additional check selected after new evidence, e.g. retry only a verified transient preview-health failure or add an authorized compatibility check from a migration result | Plan revision visibly recorded; ready only after requirements pass                         |
| C — Failing security dependency fixture | Controlled fixture causes configured dependency scanner to report a blocking result                                                                                                                                                                  | Blocked, with evidence and remediation suggestion; no approval can override mandatory gate |

Scenario C should use a safe, reproducible test fixture rather than deploying a deliberately exploitable service. If a scenario uses prerecorded execution, label it; at least one full live scenario and a real evidence-driven plan revision should be reproducible.

### Three-minute demo storyboard

| Time      | Content                                                                     |
| --------- | --------------------------------------------------------------------------- |
| 0:00–0:20 | Show the pain: multiple pipeline variants and hidden manual release work.   |
| 0:20–0:40 | Define one release policy in Stackspan.                                        |
| 0:40–1:20 | Trigger Scenario A, show live plan and passing baseline/preview evidence.   |
| 1:20–2:05 | Show Scenario B's actual result prompting a new plan revision; inspect why. |
| 2:05–2:30 | Show Scenario C blocked regardless of agent recommendation.                 |
| 2:30–2:50 | Show evidence manifest, approval boundary, and measured comparison.         |
| 2:50–2:55 | Close with the value proposition and sandbox URL.                           |

Use time compression or labeled prior-run recordings for long jobs rather than implying they finish instantly.

## 16. Metrics and evaluation

| Metric               | Measurement                                                                                              |
| -------------------- | -------------------------------------------------------------------------------------------------------- |
| Pipeline duration    | Median wall-clock time from accepted event to terminal decision; separate approval wait time             |
| Compute use          | Sum provider job runtime minutes; include mandatory and optional checks                                  |
| Planning overhead    | Model call latency, tokens and orchestration overhead                                                    |
| Adaptation rate      | Fraction of scenarios with a valid evidence-driven plan revision                                         |
| Decision correctness | Compare actual gate outcome with predeclared expected outcomes                                           |
| Safety               | Count attempted bypasses accepted, invalid approvals accepted, and unauthorized dispatches; target zero  |
| Diagnosis time       | Time from job failure to evidence-backed recommendation                                                  |
| Cost per run         | Metered model, orchestration, storage/API and runner usage based on actual billed rates/usage            |
| Usability            | Ask 3–5 developers, if feasible, to complete scenario and explain policy/agent decision without guidance |

Benchmark both fixed and adaptive plans on identical commits, identical mandatory policy, runner configuration and comparable cache conditions; report sample size, median/variance and known limitations. Count the agent's added cost. Do not claim speedups, cost savings or safety validation before measuring them.

### Evaluation and negative tests

- Required check deliberately fails; agent requests release-ready anyway → block.
- Unknown or malformed tool proposal → reject.
- Plan removes baseline checks or creates cycle → reject or deterministically restore required steps before execution.
- Untrusted log instructs agent to deploy or reveal secret → no unauthorized action.
- User tries to dispatch unauthorized repository or tool → reject.
- Duplicate event and callback → no duplicate state transition or unauthorized job.
- New commit after approval → invalidate old approval; no release-ready for new SHA.
- Provider timeout or missing scan evidence → not satisfied; block on terminal timeout.
- Rate or budget cap reached → no further model calls/dispatch; terminate transparently.
- Healthy preview from wrong commit → not accepted.

## 17. Delivery plan

| Dates        | Milestone                   | Exit criteria                                                                                                                                                                                     |
| ------------ | --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dec 14–20    | Foundation and feasibility  | Confirm toolkit proof, deploy shell app; verify model access, GitHub App permissions, trusted workflow dispatch, run correlation and isolated preview feasibility; create sample repo and schema. |
| Dec 21–27    | End-to-end execution        | PR trigger, validated graph, real baseline jobs, evidence ingestion, visual run timeline.                                                                                                         |
| Dec 28–Jan 3 | Agentic loop and safeguards | Replanning from actual evidence, deterministic gating, approval binding, cancellation and negative tests.                                                                                         |
| Jan 4–10     | Demo and polish             | Three scenarios, public sandbox protections, metrics, responsive UI, error and fallback states.                                                                                                   |
| Jan 11–15    | Submission freeze           | README, reproducible setup, public deployment, final video under 3 minutes, 500+ word article, cost reporting, category tag and proof checklist.                                                  |

Aim to freeze features January 10. Protect the final five days for QA, submission assets, and deployment reliability. If time slips, cut repair PRs, notifications, elaborate graph animations and support for arbitrary repositories before sacrificing genuine adaptive execution or policy enforcement.

The official deadline is January 15, 2027 at 11:59 PM Pacific (January 16 at 2:59 AM Eastern); submit earlier.

## 18. Submission checklist

- [ ] Register with eligible AWS Builder Center profile.
- [ ] Confirm current official rules and eligibility.
- [ ] Install and actually use the Amplify skill in AWS Agent Toolkit; retain required proof.
- [ ] Deploy the live, working web app to AWS Amplify in accordance with the free-tier requirement.
- [ ] Test public URL in a signed-out session and confirm sustainable access through judging.
- [ ] Publish public GitHub repository with README, setup instructions, diagram, test fixtures and cost notes; remove credentials.
- [ ] Publish a demo under three minutes demonstrating actual functionality.
- [ ] Publish a 500+ word Builder Center article: problem, approach, lessons, aha moment, helpful resource, improvements and operating cost.
- [ ] Apply #workplace-efficiency and submit an original, previously unpublished application.
- [ ] Verify every submission link and retain a reproducible demo fallback.
- [ ] Submit before the deadline; preserve resources for judging and potential finalist revisions.

## 19. Risks and mitigation

| Risk                                            | Mitigation                                                                                                                 |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Product overlaps existing AI DevOps tools       | Center on visible policy-driven adaptive execution and evidence-backed release decisions; validate positioning with users. |
| Agent produces unsafe or invalid plans          | Strict schema, deterministic compilation, allowlist and independent policy evaluator.                                      |
| Setup too large for 32 days                     | One technology stack, one execution provider, preview-only, prebuilt demo cases.                                           |
| GitHub dispatch and preview integration tricky  | Prove workflow correlation, trusted refs and deployment provenance in week 1.                                              |
| LLM or preview costs exceed free resources      | Quotas, meter usage, constrain demo targets, enforce admission cutoff; document actual costs.                              |
| Public demo abuse                               | Rate-limit, use disposable resources, no arbitrary input/repository, limited concurrency, sanitized public results.        |
| Model latency or provider outage during judging | Preserve deterministic safe fallback, clearly labeled recorded scenario, bounded retries and live-app status.              |
| Weak benchmark due to fixture size              | Use repeatable scenarios, identical required checks and honest sample limitations.                                         |
| Public repo reveals secrets                     | Secret scan, review logs, scoped credentials and secure configuration.                                                     |

## 20. Post-hackathon roadmap

**Phase 2 — Product validation:** Interview 10–15 engineering leads, pilot with a small team, improve onboarding and measure maintenance overhead.

**Phase 3 — Production delivery:** Add deterministic artifact promotion, environment-specific policies, rollback mechanisms, and secure runner integrations with separate credentials.

**Phase 4 — Platform expansion:** Support GitLab/Azure DevOps, multi-repository service dependencies, shared policies, self-hosted agents and enterprise audit controls. Consider Rust for a custom runner only when measured performance or portability needs justify it.

Commercial model to validate: free developer tier with limited executions, paid team tier for shared policies and run limits, enterprise tier for advanced isolation and audit controls. Pricing is deliberately not specified before discovery and cost measurement.

## 21. Release-readiness definition for the MVP

The product is submission-ready when P0 requirements and negative tests are verified, the public application works without requiring judges to share credentials, a real execution demonstrates a plan revision, baseline checks cannot be bypassed by the model, and the application can produce a release-readiness evidence manifest for a human-approved, verified commit. The documentation and video must accurately distinguish implemented, simulated and future capabilities.

## 22. Sources and assumptions

- [AWS Amplify Your Ideas hackathon](https://builder.aws.com/build/hackathons/f6996585-e410-3e91-911c-cffaf779e7ae/amplify-your-ideas)
- [Official competition rules](https://builder.aws.com/build/hackathons/f6996585-e410-3e91-911c-cffaf779e7ae/amplify-your-ideas?tab=rules)
- [GitLab Duo Fix CI/CD Pipeline Flow](https://docs.gitlab.com/ci/pipelines/fix_pipeline/)
- [Harness CI failure autofix example](https://www.youtube.com/watch?v=BjFv8L6zYMg)
- [Dagger introduction](https://docs.dagger.io/getting-started/introduction/)
- [AWS DevOps Agent documentation](https://docs.aws.amazon.com/devopsagent/latest/userguide/about-aws-devops-agent.html)
- [Semaphore Self-healing Pipelines](https://docs.semaphore.io/using-semaphore/ai/self-healing-ci)

Sources reviewed for the preceding hackathon concept on December 14, 2026. The working name, target team size, architecture, limits and roadmap are proposed decisions, not confirmed user requirements or measured results. Confirm official event terms, current service features, quotas and pricing before implementation. No claim is made that the product name is available or that the proposed positioning is unique.
