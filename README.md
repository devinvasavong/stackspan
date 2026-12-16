<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/logo-dark.png">
    <img src="docs/media/logo-light.png" alt="Stackspan" width="320">
  </picture>
</h1>

Stackspan is an evidence-led release control plane for GitHub pull requests. For each change it reads what changed, plans the checks the release policy requires (Amazon Bedrock may propose more), runs them as fixed GitHub Actions workflows, revises the plan when a check's real output calls for more evidence, and deploys a verified preview to AWS Amplify. A deterministic gate, not the model, decides whether a run is release-ready, and only a maintainer can approve it. Approval records a release-ready decision and an evidence manifest; Stackspan never deploys to production.

Built for an AWS hackathon. The product requirements are in [PRD.md](./PRD.md); [Status](#status) lists what is implemented, simulated and not yet built.

![A Stackspan run revising its plan: the migration compatibility check reports that legacy_newsletter.email was dropped, so a data migration check is added at revision 2 and the run waits for approval.](docs/media/scenes/replan.png)

## What is here

- `apps/web` — Next.js landing page (`/`) and dashboard (`/dashboard`): onboarding, runs, plans and their revisions, the release gate and approval, audit log, policy editor, preview target, usage, and the public demo. Every page reads the API.
- `crates/stackspan-core` — Rust domain logic with no I/O: release policy validation, change analysis, the plan compiler, the tool catalog, replanning rules, failure classification and the release gate.
- `crates/stackspan-github` — Rust GitHub App client: installation and user verification, repository-scoped tokens, pull request files, workflow dispatch, and workflow run results and artifacts.
- `services/api` — Rust HTTP API (axum): webhooks, runs, the dispatcher and collector, approval, audit history, operational limits and the demo. Runs on Lambda behind API Gateway, or locally on port 8787, where it also serves the AWS Emulator inspector (`GET /emulator`).
- `templates/repository` — the two workflows and release policy a connected repository needs; see its README.
- `infra/terraform` — AWS foundation: API Gateway, Lambda, DynamoDB, S3 evidence storage, IAM, and CloudWatch logs.
- `infra/local` — Docker setup for the AWS Emulator, with AWS telemetry disabled.

## Architecture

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

- **One Rust binary, two roles.** The API Lambda answers the dashboard and GitHub's webhooks; the worker Lambda (`STACKSPAN_ROLE=worker`) takes the slower steps from SQS: planning, dispatch and collecting results. Locally both run in one process, with an in-process queue.
- **The model proposes; `stackspan-core` decides.** Bedrock may suggest a plan, but the plan compiler, replanning rules and release gate are deterministic Rust with no I/O, and they decide from the policy and GitHub's own record of each run.
- **State and evidence.** Runs, policy versions, sessions, the audit history and usage slots live in DynamoDB, each change a versioned conditional write. On approval, the evidence manifest is also written to S3 under its SHA-256, which S3 verifies, and never overwritten (`services/api/src/evidence.rs`).
- **No Cognito or Step Functions.** People sign in through the GitHub App installation, and each session works on one repository, which people with several choose and switch. SQS and DynamoDB's conditional writes give the retries and single dispatch that Step Functions would have, the fallback PRD §10 allows.

## Prerequisites

- Rust stable and Cargo (see `rust-toolchain.toml`)
- Node.js 22+ and npm
- Terraform 1.6+ (the AWS provider is pinned to major version 6)
- AWS CLI credentials for the target account and region, when deploying infrastructure
- [cargo-lambda](https://www.cargo-lambda.info/guide/installation.html) to package the Rust Lambda

No AWS resources are created by the local development commands below.

## Run locally

From the repository root:

```sh
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

Start the dashboard:

```sh
cd apps/web
npx --yes pnpm@10.32.1 install --frozen-lockfile
npx --yes pnpm@10.32.1 dev
```

Open <http://localhost:3000> for the landing page, or <http://localhost:3000/dashboard> for the dashboard. The dashboard needs the API for its data; until a repository is connected, pages say so. The AWS Emulator explorer setup is described below.

## Connect GitHub locally (onboarding steps 1–3)

The API installs a GitHub App on the repositories you choose and verifies the install. You need your own GitHub App for development:

1. On GitHub, open **Settings → Developer settings → GitHub Apps → New GitHub App**.
2. Set **Homepage URL** to `http://localhost:3000` and **Callback URL** to `http://localhost:3000/api/github/setup`. The dashboard proxies the API at `/api` (`apps/web/next.config.ts`, target `STACKSPAN_API_URL`, default `http://localhost:8787`), so the session cookie belongs to the dashboard's own site.
3. Turn on **Request user authorization (OAuth) during installation**. GitHub then sends the user back to the callback with a code after they install.
4. Under **Webhook**, clear **Active** for now; step 5 below turns it on.
5. Under **Repository permissions**, set **Contents**, **Variables** and **Pull requests** to *Read-only* and **Actions** and **Checks** to *Read and write*. **Metadata** is read-only by default. Variables lets Stackspan check the preview workflow's settings in step 4; it never writes them. Actions is for dispatching the catalog's workflows and reading their results. Checks is for the [pull request check](#the-pull-request-check). If you add a permission to an existing app, accept it on the installation too.
6. Create the app, then generate a client secret and a private key. The private key downloads as a `.pem` file; keep it outside the repository.
7. Copy `services/api/.env.example` to `services/api/.env` and fill it in, including `GITHUB_APP_PRIVATE_KEY_PATH`. The `.env` file is gitignored; never commit it.

Then start AWS Emulator (see [Emulate AWS locally](#emulate-aws-locally)), the API through the wrapper, and the dashboard, each in its own terminal from the repository root:

```sh
docker compose -f infra/local/compose.yaml up --build    # AWS Emulator on 127.0.0.1:9297
./scripts/with-local-aws.sh cargo run -p stackspan-api       # http://localhost:8787
cd apps/web && npx --yes pnpm@10.32.1 dev                 # http://localhost:3000
```

The API reads `services/api/.env` wherever it is started from.

Open <http://localhost:3000/dashboard/repositories/connect> and choose **Install on GitHub**. On GitHub, choose **Only select repositories** and pick one or more. GitHub sends you to the API's callback, which verifies the install and redirects back to the connect page with `?result=` saying how it went. With one repository, Stackspan connects it; with several, in one account or across your organizations, the page asks which one. Signed cookies remember the choice and the list for one hour, so you can switch from the top bar without signing in again, but every page and every action works on the connected repository only. "All repositories" is refused: the app should see only what it releases.

If the app is already installed, for example from GitHub's own pages, or the hour is up, choose **Connect existing install**. GitHub only asks you to sign in, and Stackspan finds the install.

The connect page then shows each step's real state:

- **Step 2** asks the API for a token limited to that repository with read-only contents access, and looks for `.github/workflows/stackspan-ci.yml`, `.github/workflows/stackspan-preview.yml` and `stackspan.policy.yml` on the default branch. Missing files are listed; **Check again** re-runs the check after you add them.
- **Step 3** is the release policy editor at <http://localhost:3000/dashboard/policy>. It starts from the repository's `stackspan.policy.yml` (or a recommended policy), validates every rule in Rust (`stackspan-core`), and saves numbered, immutable versions. A save based on an outdated version is refused rather than overwriting someone else's.
- **Step 4** is the preview target at <http://localhost:3000/dashboard/previews/target>: the AWS region, Amplify app ID, preview branch, IAM role ARN and health path. The branch can't be the default branch or a production name, and the preview address is derived from the app and branch, never typed. Stackspan stores the role ARN as a reference only. After saving, it reads the repository's `STACKSPAN_*` Actions variables and shows which are missing or differ, with `gh variable set` commands to fix them. If the app was created before the Variables permission was added, accept the new permission on the installation first.
- **Step 5** turns on pull request events. In the GitHub App's settings, enable the webhook, set its URL to the API's `/webhooks/github`, set a webhook secret, grant **Pull requests: Read-only** and subscribe to **Pull request** events. Put the same secret in `GITHUB_WEBHOOK_SECRET` in `services/api/.env`. GitHub can't reach `localhost`, so forward deliveries locally with a tunnel (for example `gh webhook forward` or smee.io) pointed at `http://localhost:8787/webhooks/github`. Every delivery's `X-Hub-Signature-256` is checked, a redelivered `X-GitHub-Delivery` is acknowledged once and ignored after, and each opened, pushed, reopened or ready pull request records its exact head commit; a newer commit supersedes the previous one. The step is done once the first event arrives.
- **Runs and change analysis.** Each new pull request head commit creates a run pinned to that commit; the run it replaces is superseded. The run is analyzed right away: Stackspan reads up to 300 changed files through the GitHub App (**Pull requests: Read-only**), refuses the list if the pull request has already moved to another commit, and classifies the files in `stackspan-core` (`change_analysis`). Each triggered policy condition lists the files that are its evidence, and anything the analysis couldn't settle (a cut-off file list, changed workflow files, a deleted migration, binary changes) is shown as needing a person's eye. A failed analysis can be retried from the run page.
- **Plan generation.** An analyzed run is planned: when `BEDROCK_MODEL_ID` is set, Amazon Bedrock (Converse API) proposes an execution graph from the analysis, the policy and the fixed tool catalog; otherwise the policy alone plans. Either way `stackspan-core`'s plan compiler decides what can run: it drops unknown tools, duplicate nodes, bad dependencies and cycles, restores every required and condition-required check, adds prerequisites (a build before tests, a deployment before the health check), trims optional checks to fit `max_execution_minutes`, and lists every correction on the run page next to the graph. A proposal with any field outside the schema is refused outright. When some changed files weren't read, every condition is treated as triggered. The time estimate is the longest dependency chain, since independent checks run in parallel, and a model's extra dependency is ignored if it would push that chain past the limit.
- **Job dispatch.** A planned run that fits its time limit is dispatched as soon as it's planned. Stackspan claims the run (so two requests can't both dispatch it), then starts each check whose dependencies are met by dispatching its workflow from a fixed map (`stackspan-ci.yml` for build, tests, scans and migration checks; `stackspan-preview.yml` for the preview). The workflows run on the repository's default branch, so a pull request can't change the definitions that check it, with the run id, the exact commit and the attempt as validated inputs. This needs **Actions: Read and write** on the GitHub App. Each check's job, its GitHub workflow run link and any refusal show on the run page; a failed dispatch can be retried with **Dispatch again**, which only re-sends the checks that didn't start. Checks that wait on others start once their results arrive.
- **Result collection.** When a workflow run finishes, GitHub sends a `workflow_run` event (subscribe the GitHub App to **Workflow runs**); the delivery only says which run to look at. Stackspan reads the run and its artifacts from GitHub's API and counts a result only if it is the exact run Stackspan dispatched: same id and repository, a `workflow_dispatch` of the expected workflow file, from the default branch, and still on its first attempt. A re-run started by hand in GitHub, a cancelled or skipped run, or a build that passed without its `build-<sha>` artifact (and the digest GitHub computed for it) is shown as *doesn't count* and can't satisfy a gate. The evidence file the workflow uploads isn't trusted for pass or fail, because the pull request's code ran on the same runner. Each result's evidence (conclusion, the workflow's revision, artifact digests) is saved on the job; finished checks unblock the next ones, and the run ends as **checks failed**, or goes to the release gate. While a run executes, the run page also asks the API to read results every 10 seconds, in case a delivery was missed (`POST /repositories/{id}/runs/{run_id}/collect`). Every run update is a versioned conditional write, so a result and a dispatch landing at once can't overwrite each other.
- **Release gate and approval.** When every planned check has passed, a deterministic gate judges the run on its own (`crates/stackspan-core/src/release.rs`). It works out what the policy requires from the policy version the run was planned under, the change analysis's conditions and any evidence-driven plan revisions, never from the plan's node list. So a plan that left out a required check can't make a release ready. Each required check needs a result that counts: GitHub's record of the dispatched workflow run succeeding on its first attempt, and for the build, its unexpired `build-<sha>` artifact with a digest. A run that passes waits for approval; otherwise it's **blocked**, with each problem listed. Only a maintainer (Maintain or Admin role on GitHub, checked live) can approve or reject (`POST /repositories/{id}/runs/{run_id}/decision`). An approval must name the commit and plan revision the person saw, the pull request must still be open with that commit as its head, and the gate is evaluated again inside the save. Approving deploys nothing. It records a **release-ready** decision bound to the commit, policy version, plan revision, build digest and preview, plus an evidence manifest whose SHA-256 digest is stored with it (`GET …/manifest`, served byte for byte). When `EVIDENCE_BUCKET` is set, the manifest is also written once to S3, under a key holding that digest; S3 checks the bytes against it and refuses to overwrite the object. If S3 is unavailable, the approval stands and the next download tries again. A new push supersedes the run and its approval.
- **Failure handling.** A check that doesn't pass is classified from GitHub's own record: the run's conclusion and, for a `failure`, the first step that failed (`crates/stackspan-core/src/failure.rs`). *Infrastructure* (setting up, checking out, installing, uploading, a timeout, a cancellation Stackspan didn't ask for) retries on its own, up to the policy's `max_transient_retries_per_node`. *Setup* (inputs, repository variables, the fixture, AWS credentials, the preview deployment) waits for a person to fix it and press **Retry** (`POST /repositories/{id}/runs/{run_id}/retry`); infrastructure failures past the limit can be retried the same way. A *failed check* (the build, tests, scan, migration or preview health) needs a new commit, and a result that isn't the run Stackspan dispatched is never retried. Each attempt is a new dispatch with its own attempt number, and only the latest counts at the gate.
- **Audit history.** Every run keeps an append-only history (`services/api/src/audit.rs`), shown as **Activity** on the run page: the pull request event that started it, the analysis, the plan and the policy version it used, each dispatch and result (with its failure kind and step), retries and who asked for them, plan revisions, the gate's verdicts, the decision and its manifest digest, and supersession. Refused requests are recorded too, with who asked and why: an approval by someone without the Maintain role, a retry of a failed check. Events are derived by comparing the run before and after each save and are written in the same conditional write, so the history can't disagree with the run.
- **Operational limits.** The server enforces its own caps whatever a repository's policy says, because the policy lives in the repository (`services/api/src/limits.rs`). A repository may have `STACKSPAN_MAX_ACTIVE_RUNS` runs (default 2) dispatching or executing at once; another run waits, planned, and starts when one finishes. Slots are one record saved with compare-and-swap, so two runs can't both take the last one, and a slot whose run finished or never started frees itself. A run stops as **limit reached** once it runs longer than its policy's `max_execution_minutes` or `STACKSPAN_MAX_EXECUTION_MINUTES` (default 60), whichever is lower. Automatic retries per check are capped by `STACKSPAN_MAX_RETRIES_PER_CHECK` (default 3). Per repository and UTC day, `STACKSPAN_CHECKS_PER_DAY` (default 60) GitHub Actions runs may start: a run that would go over stops. After `STACKSPAN_MODEL_CALLS_PER_DAY` (default 25) model calls, plans come from the policy alone, which costs nothing, and say so. `GET /repositories/{id}/usage` returns the limits and today's use.
- **Public demo.** `/dashboard/demo` shows three prepared pull requests in the demo repository ([`stackspan-demo`](https://github.com/devinvasavong/stackspan-demo)): **A** restyles the store (baseline checks and preview only), **B** changes the checkout API and adds a migration that drops a legacy table (the migration check's report of the dropped column adds the data migration check in a new plan revision), and **C** pins lodash 4.17.20, whose high-severity advisories fail the required dependency scan so the gate stays blocked. Anyone can launch a scenario without a GitHub account (`POST /demo/runs`). The server runs the pull request again at its current head through the real pipeline, with its own installation on the demo repository (`services/api/src/demo.rs`). Visitors pick a scenario, never a repository or input; a scenario runs once at a time, launches per UTC day are capped (`STACKSPAN_DEMO_LAUNCHES_PER_DAY`, default 12), and every operational limit applies. Visitors can't approve, and what they see is sanitized: no installation id or decision note, and people appear as roles, not GitHub logins. A finished live run can be saved as the scenario's recording with `node scripts/record-demo.mjs <scenario> <run_id>`. Recordings are replayed under a "Recorded, not live" label, never presented as live.
- **Adaptive replanning.** Output from a job that ran pull request code may only *add* checks, never pass or remove one. Today there is one rule: when **Migration compatibility** passes and its `stackspan-evidence-migration_compatibility-<attempt>` artifact reports dropped columns (`stackspan-evidence.json`, read up to 64 KiB, at most 20 `table.column` names), Stackspan adds **Data migration check**, which runs the migration against `db/fixtures/production_sample.sql`, read from the default branch (never the pull request) and loaded before any of the pull request's code runs (input `fixture=production_sample`, fixed by Stackspan). The new plan keeps every node and job, takes its edges from the tool catalog, and must fit the plan's own policy version: `max_plan_revisions` and `max_execution_minutes`. A change that doesn't fit is recorded as refused, and a run whose checks all passed then ends **checks failed**, because a needed check never ran. The run page lists each plan change under **Checks → Plan changes**. A connected repository needs the current `stackspan-ci.yml` and `stackspan-preview.yml` from `templates/repository/`, plus `db/fixtures/production_sample.sql`.

Saved versions go to the DynamoDB table named by `APP_STATE_TABLE`: in AWS Emulator locally, the Terraform table on AWS. Locally the API uses DynamoDB only when it runs through `scripts/with-local-aws.sh`, so it never reaches real AWS by accident, and it creates the table if it is missing. Otherwise, and if the emulator is down, versions are kept in memory and the API's log says so. Versions survive API restarts but not emulator restarts: the emulator keeps everything in memory. To run the DynamoDB test as well: `./scripts/with-local-aws.sh env DYNAMODB_TEST=1 cargo test -p stackspan-api dynamodb`.

If the install covered all repositories or several, uninstall the app from **Settings → Applications → Installed GitHub Apps** and install it again with **Only select repositories**.

## Emulate AWS locally

Use the official [AWS Emulator](https://github.com/aws/aws-emulator) for local AWS API development. It is a good fit for this Rust project and requires no AWS account or real credentials. It runs in memory, so emulated resources are discarded when it stops. It is for development and functional testing only—not production, security/IAM validation, or a replacement for checking deployments on AWS. AWS service and Terraform fidelity varies; check the current [service fidelity](https://docs.aws.amazon.com/emulator/latest/userguide/fidelity.html) before relying on a workflow.

Compared with LocalStack, AWS Emulator is the AWS-maintained option and is especially convenient for this Rust project; LocalStack remains a useful alternative if you need a feature AWS Emulator does not yet support. Both emulate APIs rather than reproducing every managed service behavior. The emulator currently provides Docker instructions rather than a prebuilt image. This repository builds its image from AWS's official Amazon Linux package. Docker must be running.

In one terminal, start it:

```sh
mkdir -p "$HOME/.aws/emulator"
docker compose -f infra/local/compose.yaml up --build
```

The Compose file binds the API to `127.0.0.1:9297`, limits memory to 2 GiB, persists only emulator-generated local credentials/certificates under `~/.aws/emulator`, and turns telemetry off. The emulator's actual AWS resources remain in memory. The Dockerfile defaults to the `aarch64` package for Apple Silicon; on an x86-64 machine use:

```sh
AWS_EMULATOR_ARCH=x86_64 docker compose -f infra/local/compose.yaml up --build
```

In another terminal, route AWS CLI or SDK commands through the wrapper:

```sh
./scripts/with-local-aws.sh
./scripts/with-local-aws.sh aws s3api list-buckets
./scripts/with-local-aws.sh aws dynamodb list-tables
```

The wrapper verifies the local health endpoint and emulator-generated certificate/credentials, points AWS clients at the emulator, disables metadata credential lookup, and unsets common real-credential variables. Use it for every command you intend to run locally; a command launched without the wrapper can still use your regular AWS configuration. The default command should report the emulator's dummy account (`000000000000`), not your AWS account. AWS CLI v2.35.0 or later is recommended for the global endpoint configuration.

The dashboard's **AWS Emulator** page (`http://localhost:3000/dashboard/emulator`) provides a read-only DynamoDB browser when the API is launched through the wrapper. It lists tables and scans at most 50 items per table; it never exposes write operations. Start the API with:

```sh
./scripts/with-local-aws.sh cargo run -p stackspan-api
```

Keep the emulator terminal running, then open the dashboard. The page displays an unavailable state if the API was not started with the local endpoint and CA configuration. The inspector is disabled in Lambda and pins requests to the emulator's loopback endpoint; do not use it to inspect real AWS resources.

The emulator is not a complete local AWS deployment environment. In particular, it does not reproduce Amplify Hosting's real build/deploy behavior, and passing emulator tests does not establish that Terraform will work against it or that a deployment is secure. Use it to develop/test supported AWS API interactions; validate Terraform plans and the eventual Amplify deployment in a dedicated AWS sandbox account.

References: [AWS announcement](https://aws.amazon.com/blogs/aws/aws-builds-new-paths-from-idea-to-app-for-developers/), [Docker setup](https://docs.aws.amazon.com/emulator/latest/userguide/getting-started-docker.html), [SDK endpoint configuration](https://docs.aws.amazon.com/emulator/latest/userguide/point-sdk-to-emulator.html), and [security limitations](https://docs.aws.amazon.com/emulator/latest/userguide/security.html).

## Deploy the AWS foundation

1. Review the AWS account, region, resource costs, and Terraform configuration. This scaffold creates billable AWS resources.
2. Package the Rust function from the repository root:

   ```sh
   cargo lambda build --release --arm64 --output-format zip --package stackspan-api
   ```

3. Configure local AWS credentials using your normal AWS CLI profile workflow.
4. Initialize and review a plan before applying. The GitHub App's slug and client ID aren't secrets, so they are Terraform variables; set `bedrock_model_id` to plan with a model (it also grants the API `bedrock:InvokeModel`; leave it out to plan from the policy alone):

   ```sh
   terraform -chdir=infra/terraform init
   terraform -chdir=infra/terraform plan -var github_app_slug=<slug> -var github_client_id=<client id> \
     -var web_origin=<dashboard origin> -var bedrock_model_id=<model or inference profile>
   terraform -chdir=infra/terraform apply   # same -var flags
   ```

   The public demo is on by default, using `stackspan-demo`; `demo_repository`, `demo_repository_id`, `demo_pulls` and `demo_launches_per_day` change it, and an empty `demo_repository` turns it off. Its runs need the preview health check, so connect the demo repository once and save its preview target (step 7).

   To get a cost alert, put `budget_alert_email = "<your address>"` in `infra/terraform/terraform.tfvars`, which is not committed; `monthly_budget_usd` sets the amount (10 by default). The API rejects requests above 20 a second (bursts of 40) with a 429; `api_throttle_rate_limit` and `api_throttle_burst_limit` change that.

5. Put the API's secrets into the Secrets Manager secret Terraform created. Terraform makes only the empty secret, so the values never enter Terraform state. The script reads them from `services/api/.env` (`GITHUB_CLIENT_SECRET`, `GITHUB_WEBHOOK_SECRET`, `SESSION_SECRET`, which is required on Lambda) and the `.pem` file at `GITHUB_APP_PRIVATE_KEY_PATH`, and pipes them to the AWS CLI without printing them:

   ```sh
   scripts/put-api-secret.sh "$(terraform -chdir=infra/terraform output -raw api_secret_arn)"
   ```

   The function reads the secret when an instance starts (`STACKSPAN_SECRETS_ARN`), and only those four names; anything else in the secret is ignored. If the secret can't be read, the function fails to start rather than running half-configured. After changing the secret, apply again with a rebuilt function so new instances start.
6. In the GitHub App's settings, set the webhook URL to the `github_webhook_url` output (GitHub posts to API Gateway directly), and the callback and setup URLs to `<dashboard origin>/api/github/setup`. The browser only ever talks to the dashboard's origin: its `/api` routes proxy to the API (`STACKSPAN_API_URL`, set on the Amplify app before its first build). A dashboard running locally against the deployed API works the same way: start it with `STACKSPAN_API_URL=<api_base_url output>`.

7. Previews deploy to their own Amplify app, never the dashboard's. In the Amplify console, create an app from the connected repository (for example `stackspan-demo`), add the preview branch (`stackspan-preview`) and turn off its automatic builds: Stackspan starts each deployment. Amplify builds a branch's head, so before each deployment `stackspan-preview.yml` moves the preview branch to the commit Stackspan checked (a ref update with the workflow's own token, which needs `contents: write` for that job). The branch belongs to Stackspan: work on other branches. The workflow refuses to move the default branch, a production name, or the head branch of an open pull request. Then apply with `-var preview_repository=<owner/name> -var preview_amplify_app_id=<that app id>`. If the repository uses GitHub's immutable OIDC subjects (`gh api repos/<owner>/<name>/actions/oidc/customization/sub` shows `use_immutable_subject: true`), also pass `-var preview_oidc_subject_prefix=<its sub_claim_prefix>`; otherwise AWS answers *Not authorized to perform sts:AssumeRoleWithWebIdentity*. Terraform creates the account's GitHub Actions OIDC provider (`-var create_github_oidc_provider=false` if the account has one) and an `stackspan-preview` role that only that repository's workflows on its default branch can assume, allowed to start and read jobs on that one Amplify branch. Put the `preview_role_arn` output and the new app id in Stackspan's preview target, and set the repository variables it lists.

The default Lambda artifact path is `target/lambda/stackspan-api/bootstrap.zip`. Override it with `-var lambda_zip_path=...` if your build output differs. `web_origin` must be the exact dashboard origin, with its scheme (`http://localhost:3000` or the Amplify site's address), and no trailing slash: the API sends the browser back there after GitHub, and CORS allows only it.

Planning with a model, dispatch and result collection happen after a webhook is answered. Deployed, the API puts each of these tasks on an SQS FIFO queue (`STACKSPAN_QUEUE_URL`, one message group per run), and a worker Lambda runs them: the same `bootstrap.zip`, started with `STACKSPAN_ROLE=worker` (`infra/terraform/worker.tf`). A Lambda instance can freeze once its response is sent, so work started inside the API could stop partway; the queue keeps it. Each task is a state-machine step that does nothing if its run has moved on, so a task delivered twice is harmless. A task that fails to save is retried, and after five tries moves to the dead-letter queue (`work_dead_letter_queue_url` output); the run page's polling and **Dispatch** button still recover a run. A dispatch records a claim (an id and a time) on the run; if it dies after starting some workflows but before saving them, the claim goes stale after 5 minutes and the next dispatch (the queue's retry, a result collection, or **Resume dispatch** on the run page) takes over. It first lists the workflow's recent runs and adopts any titled `<run>/<node> #<attempt>`, so nothing starts twice, and only the claim's holder can save the result. Locally, with no `STACKSPAN_QUEUE_URL`, tasks run inside the API process as before.

Terraform does not create the dashboard's Amplify app. Create it in the Amplify console from this repository, with `apps/web` as its root directory, and set `STACKSPAN_API_URL` to the `api_base_url` output before the first build (it is read at build time). Then set `web_origin` to the app's address and apply again.

For anything shared or long-lived, configure a secured remote Terraform backend and lock down state access before applying. Terraform state can contain sensitive infrastructure data; never commit state, plans, credentials, or `.tfvars` files. Use a separate sandbox AWS account, set a budget alert, and run `terraform destroy` when you no longer need the resources.

## The pull request check

Each run reports to its pull request as a check named **Stackspan release gate**: pending while checks run and while it waits for a maintainer, green once a maintainer approves, and red when a check fails or the policy blocks it. A new run cancels the check of the one it replaced. The check only reports. If GitHub is down or the app lacks the **Checks** permission, runs carry on and the API's log says why the check is missing.

To keep a pull request from merging until Stackspan approves it, add **Stackspan release gate** to the required status checks of the repository's branch ruleset, with this GitHub App as its source.

## Status

**Implemented** (PRD §7, FR-01 to FR-17): repository onboarding, signed and deduplicated webhooks, change analysis, versioned release policies, Bedrock planning behind a deterministic plan compiler, workflow dispatch, result collection, evidence-driven replanning, failure classification and retries, the release gate, maintainer approval with an evidence manifest, Amplify preview deployment and health check, audit history, operational limits, and the public demo.

**Limited or simulated:**

- Replanning has one rule: a migration that drops columns adds the data migration check.
- Locally, AWS services come from AWS Emulator, not AWS. It does not reproduce Amplify builds.
- Demo recordings are earlier real runs, replayed under a "Recorded, not live" label.
- Previews deploy to AWS Amplify only. Approval produces a release-ready decision; nothing is deployed to production.

**Not built** (PRD P1 and P2): repair proposals, notifications, a measured comparison with a fixed pipeline, production deployment, and providers other than GitHub Actions.

Never let model output choose arbitrary commands, workflows, repositories, credentials, or deployment targets. Treat repository content and job logs as untrusted input.

## License

Stackspan is source-available under the [PolyForm Noncommercial License 1.0.0](./LICENSE.md). You may read, run and change it for any noncommercial purpose, such as personal projects, study, research, or use by a charity, school or public body. Commercial use is not permitted. To ask about a commercial license, contact [Devin Vasavong](https://github.com/devinvasavong).

The stageshow kit in [`apps/web/components/stageshow-kit`](./apps/web/components/stageshow-kit) is third-party code under the MIT License; its [license](./apps/web/components/stageshow-kit/LICENSE) applies to that folder, not the PolyForm license.
