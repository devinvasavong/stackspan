variable "aws_region" {
  description = "AWS region for the hackathon environment."
  type        = string
  default     = "us-west-2"
}

variable "name_prefix" {
  description = "Short prefix for resources created by this stack."
  type        = string
  default     = "stackspan"

  validation {
    condition     = can(regex("^[a-z][a-z0-9-]{1,14}$", var.name_prefix))
    error_message = "Use 2-15 lowercase letters, numbers, or hyphens; start with a letter."
  }
}

variable "lambda_zip_path" {
  description = "Path to the Rust Lambda ZIP, relative to infra/terraform."
  type        = string
  default     = "../../target/lambda/stackspan-api/bootstrap.zip"
}

variable "web_origin" {
  description = "Allowed browser origin for local development or the deployed Amplify app."
  type        = string
  default     = "http://localhost:3000"
}

variable "github_app_slug" {
  description = "The GitHub App's URL name (https://github.com/apps/<slug>). Not a secret."
  type        = string
}

variable "github_client_id" {
  description = "The GitHub App's client ID. Not a secret; the client secret goes in Secrets Manager."
  type        = string
}

variable "bedrock_model_id" {
  description = "Bedrock model or inference profile for plan generation. Empty: plans come from the policy alone, and the API gets no Bedrock permission."
  type        = string
  default     = ""
}

variable "preview_repository" {
  description = "GitHub repository (owner/name) whose Stackspan preview workflow may deploy previews, e.g. devinvasavong/stackspan-demo. Leave empty to skip the preview role."
  type        = string
  default     = ""

  validation {
    condition     = var.preview_repository == "" || can(regex("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", var.preview_repository))
    error_message = "preview_repository must look like owner/name."
  }
}

variable "preview_default_branch" {
  description = "The preview repository's default branch: Stackspan dispatches workflows there, so only runs on it may assume the preview role."
  type        = string
  default     = "main"
}

variable "preview_amplify_app_id" {
  description = "Amplify app the previews deploy to: a separate app connected to preview_repository, never the dashboard's own app."
  type        = string
  default     = ""
}

variable "preview_branch" {
  description = "Amplify branch the previews deploy to (Stackspan's preview target branch)."
  type        = string
  default     = "stackspan-preview"

  validation {
    condition     = can(regex("^[A-Za-z0-9][A-Za-z0-9._/-]{0,254}$", var.preview_branch)) && !strcontains(var.preview_branch, "..")
    error_message = "preview_branch must be a branch name: letters, digits, '.', '_', '/' and '-', for example \"stackspan-preview\"."
  }
}

variable "create_github_oidc_provider" {
  description = "Create the account's GitHub Actions OIDC provider. Set false if the account already has one (there can be only one per URL)."
  type        = bool
  default     = true
}

variable "preview_oidc_subject_prefix" {
  description = "The `sub` prefix GitHub puts in the preview repository's OIDC tokens. Repositories using immutable subjects include owner and repository IDs, e.g. repo:owner@123/name@456: read it with `gh api repos/<owner>/<name>/actions/oidc/customization/sub --jq .sub_claim_prefix`. Empty means the classic repo:<owner>/<name>."
  type        = string
  default     = ""

  validation {
    condition     = var.preview_oidc_subject_prefix == "" || startswith(var.preview_oidc_subject_prefix, "repo:")
    error_message = "preview_oidc_subject_prefix starts with repo:, as GitHub reports it."
  }
}

variable "preview_aws_region" {
  description = "Region of the preview Amplify app, if it isn't aws_region. Must match the repository's STACKSPAN_AWS_REGION variable."
  type        = string
  default     = ""
}

variable "api_throttle_rate_limit" {
  description = "Steady requests per second the HTTP API accepts across all routes. The dashboard polls, so leave room for a few open tabs."
  type        = number
  default     = 20
}

variable "api_throttle_burst_limit" {
  description = "Requests the HTTP API accepts at once above the steady rate."
  type        = number
  default     = 40
}

variable "budget_alert_email" {
  description = "Where AWS Budgets sends cost alerts. Empty: no budget is created. Set it in terraform.tfvars, which is not committed."
  type        = string
  default     = ""
}

variable "monthly_budget_usd" {
  description = "Monthly cost budget for the whole AWS account, in US dollars. Alerts at 80% of actual spend and when the forecast passes 100%."
  type        = number
  default     = 10
}

variable "demo_repository" {
  description = "Public demo repository (owner/name). The GitHub App must be installed on it. Empty: live demo launches are off."
  type        = string
  default     = "devinvasavong/stackspan-demo"
}

variable "demo_repository_id" {
  description = "The demo repository's numeric GitHub ID (gh api repos/<owner>/<name> --jq .id)."
  type        = string
  default     = "1497236941"
}

variable "demo_pulls" {
  description = "The demo's scenarios and their pull request numbers."
  type        = string
  default     = "a:1,b:2,c:3"
}

variable "demo_launches_per_day" {
  description = "Live demo launches allowed per UTC day, shared by all visitors."
  type        = number
  default     = 12
}
