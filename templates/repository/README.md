# Repository templates

Stackspan needs these three files on the **default branch** of a connected repository. Copy them with the same paths:

| File | Runs | Tools |
| --- | --- | --- |
| `.github/workflows/stackspan-ci.yml` | On the commit under test, with no secrets | `build`, `unit_tests`, `dependency_scan`, `integration_tests`, `migration_compatibility` |
| `.github/workflows/stackspan-preview.yml` | Without the commit's code; Amplify builds it | `deploy_preview`, `preview_health` |
| `stackspan.policy.yml` | Read by Stackspan | Required checks, conditions, approval, limits |

```sh
# From the root of the sandbox repository
cp -R /path/to/stackspan/templates/repository/.github .
cp /path/to/stackspan/templates/repository/stackspan.policy.yml .
git add .github/workflows/stackspan-*.yml stackspan.policy.yml
git commit -m "Add Stackspan workflow templates"
```

Merge them into the default branch. Stackspan always runs the default-branch copies, so templates on a pull request branch have no effect.

## What the repository must provide

| For | Needs |
| --- | --- |
| `build` | `npm run build` (Next.js) and a committed `package-lock.json` |
| `unit_tests` | A `test` script |
| `dependency_scan` | A committed `package-lock.json` |
| `integration_tests` | A `test:integration` script |
| `migration_compatibility` | A `db:migrate` script that reads `DATABASE_URL`, and `db/fixtures/<name>.sql` (default `baseline`) |

A missing script fails the check instead of passing with nothing run.

## Preview setup (AWS Amplify)

1. Create an Amplify app connected to the sandbox repository and add a branch for previews. Turn off **auto build** on that branch, so only Stackspan starts deployments.
2. Create an IAM role that GitHub Actions can assume through OIDC. In the trust policy, limit it to workflows running on the default branch:

   ```json
   {
     "Effect": "Allow",
     "Principal": { "Federated": "arn:aws:iam::ACCOUNT_ID:oidc-provider/token.actions.githubusercontent.com" },
     "Action": "sts:AssumeRoleWithWebIdentity",
     "Condition": {
       "StringEquals": {
         "token.actions.githubusercontent.com:aud": "sts.amazonaws.com",
         "token.actions.githubusercontent.com:sub": "repo:OWNER/REPO:ref:refs/heads/main"
       }
     }
   }
   ```

   Give it only `amplify:StartJob` and `amplify:GetJob` on `arn:aws:amplify:REGION:ACCOUNT_ID:apps/APP_ID/branches/BRANCH/jobs/*`.
3. Save the preview target in Stackspan (Previews → Preview target). It lists the exact values to set, and checks them once set. In the repository's **Settings → Secrets and variables → Actions → Variables**, add `STACKSPAN_AWS_REGION`, `STACKSPAN_PREVIEW_ROLE_ARN`, `STACKSPAN_AMPLIFY_APP_ID`, `STACKSPAN_AMPLIFY_BRANCH`, `STACKSPAN_PREVIEW_URL`, and optionally `STACKSPAN_HEALTH_PATH`. These are variables, not secrets: none of them grants access alone.

## GitHub App permissions

Checking that these files exist needs **Contents: Read-only**. Checking the preview variables needs **Variables: Read-only**. Starting the workflows needs **Actions: Read and write**, which comes with the dispatch step. Accept the new permission on the installation when GitHub asks.

## Protect the trusted files

Because these files decide how releases are judged, require review for changes to them: add them to `CODEOWNERS` and protect the default branch.
