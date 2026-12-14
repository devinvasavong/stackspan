# Intent

Intent is an evidence-led release control plane: it proposes and adapts CI plans while deterministic policy—not the model—decides whether a run is ready. This repository is an early scaffold based on [PRD.md](./PRD.md).

## What is here

- `apps/web` — Next.js dashboard design preview. Its run and audit information is illustrative, not connected to a repository or AWS.
- `crates/intent-core` — Rust domain logic: a fail-closed required-check evaluator and the onboarding template rules.
- `crates/intent-github` — Rust GitHub App client: install URL, CSRF state, user verification and repository scope. No server or AWS code.
- `services/api` — Rust HTTP API (axum). Runs on Lambda behind API Gateway, or locally on port 8787. Routes: `GET /health`, `GET /github/install`, `GET /github/setup`, `GET /github/templates`.
- `templates/repository` — the two workflows and release policy a connected repository needs; see its README.
- `infra/terraform` — AWS foundation for Amplify Hosting, API Gateway, Lambda, DynamoDB, S3 evidence storage, IAM, and CloudWatch logs.
- `infra/local` — Docker setup for the AWS Emulator, with AWS telemetry disabled.

The first increment deliberately does not implement GitHub webhooks, Bedrock planning, workflow dispatch, authentication, or Step Functions. Add those only with their authorization and evidence boundaries in place.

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

Open <http://localhost:3000>. The API Lambda is deployed through API Gateway; its `GET /health` route is the only implemented endpoint at this stage.

## Connect GitHub locally (onboarding steps 1 and 2)

The API installs a GitHub App on one repository and verifies the install. You need your own GitHub App for development:

1. On GitHub, open **Settings → Developer settings → GitHub Apps → New GitHub App**.
2. Set **Homepage URL** to `http://localhost:3000` and **Callback URL** to `http://localhost:8787/github/setup`.
3. Turn on **Request user authorization (OAuth) during installation**. GitHub then sends the user back to the callback with a code after they install.
4. Under **Webhook**, clear **Active** for now; webhooks come in a later step.
5. Under **Repository permissions**, set **Contents** to *Read-only*. **Metadata** is read-only by default. Add Actions and Checks permissions when dispatch is built.
6. Create the app, then generate a client secret and a private key. The private key downloads as a `.pem` file; keep it outside the repository.
7. Copy `services/api/.env.example` to `services/api/.env` and fill it in, including `GITHUB_APP_PRIVATE_KEY_PATH`. The `.env` file is gitignored; never commit it.

Then run the API and dashboard:

```sh
cd services/api && cargo run        # http://localhost:8787
cd apps/web && npx --yes pnpm@10.32.1 dev
```

Open <http://localhost:3000/repositories/connect> and choose **Install on GitHub**. On GitHub, choose **Only select repositories** and pick one. After the install, the API answers with the installation and a `scope.status`, which is `single` when exactly one repository is selected.

With a single repository, the API also checks step 2: the app requests a token limited to that repository with read-only contents access, then looks for `.github/workflows/intent-ci.yml`, `.github/workflows/intent-preview.yml` and `intent.policy.yml` on the default branch. The answer's `templates` lists each file, whether it is present and how to fix it. After adding files, open <http://localhost:8787/github/templates> to check again; a signed session cookie remembers the repository for one hour.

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

The emulator is not a complete local AWS deployment environment. In particular, it does not reproduce Amplify Hosting's real build/deploy behavior, and passing emulator tests does not establish that Terraform will work against it or that a deployment is secure. Use it to develop/test supported AWS API interactions; validate Terraform plans and the eventual Amplify deployment in a dedicated AWS sandbox account.

References: [AWS announcement](https://aws.amazon.com/blogs/aws/aws-builds-new-paths-from-idea-to-app-for-developers/), [Docker setup](https://docs.aws.amazon.com/emulator/latest/userguide/getting-started-docker.html), [SDK endpoint configuration](https://docs.aws.amazon.com/emulator/latest/userguide/point-sdk-to-emulator.html), and [security limitations](https://docs.aws.amazon.com/emulator/latest/userguide/security.html).

## Deploy the AWS foundation

1. Review the AWS account, region, resource costs, and Terraform configuration. This scaffold creates billable AWS resources.
2. Package the Rust function from the repository root:

   ```sh
   cargo lambda build --release --arm64 --output-format zip --package intent-api
   ```

3. Configure local AWS credentials using your normal AWS CLI profile workflow.
4. Initialize and review a plan before applying:

   ```sh
   terraform -chdir=infra/terraform init
   terraform -chdir=infra/terraform plan
   terraform -chdir=infra/terraform apply
   ```

The default Lambda artifact path is `target/lambda/intent-api/bootstrap.zip`. Override it with `-var lambda_zip_path=...` if your build output differs. Set `-var web_origin=...` to the exact deployed web origin before enabling browser requests from Amplify.

Terraform creates an Amplify app without a connected Git repository or branch. After publishing this repository, connect its `apps/web` app root and create the branch in Amplify. The app ID and domain are Terraform outputs.

For anything shared or long-lived, configure a secured remote Terraform backend and lock down state access before applying. Terraform state can contain sensitive infrastructure data; never commit state, plans, credentials, or `.tfvars` files. Use a separate sandbox AWS account, set a budget alert, and run `terraform destroy` when you no longer need the resources.

## Next vertical slices

1. Define versioned policy and evidence APIs in `intent-core`; expand tests for stale, missing, failed, and untrusted evidence.
2. Add repository authorization and signed/deduplicated GitHub webhook ingestion.
3. Persist scoped run and audit records in DynamoDB.
4. Add a fixed, validated GitHub Actions tool catalog and collect provider-verified outcomes.
5. Add orchestration and Bedrock planning behind independent deterministic policy evaluation.
6. Connect the dashboard to authenticated APIs; keep production deployment outside the MVP.

Never let model output choose arbitrary commands, workflows, repositories, credentials, or deployment targets. Treat repository content and job logs as untrusted input.
