# Previews (onboarding step 4): the repository's stackspan-preview.yml exchanges
# GitHub's OIDC token for short-lived credentials of this role. No AWS keys
# are stored in GitHub. Created only when a preview repository and app are set.

locals {
  preview_enabled = var.preview_repository != "" && var.preview_amplify_app_id != ""
  github_oidc_url = "token.actions.githubusercontent.com"
  # Must equal what GitHub issues; with immutable subjects that includes the
  # owner and repository IDs, so a renamed or re-created repository with the
  # same name doesn't match.
  preview_subject_prefix = var.preview_oidc_subject_prefix != "" ? var.preview_oidc_subject_prefix : "repo:${var.preview_repository}"
}

resource "aws_iam_openid_connect_provider" "github" {
  count          = local.preview_enabled && var.create_github_oidc_provider ? 1 : 0
  url            = "https://${local.github_oidc_url}"
  client_id_list = ["sts.amazonaws.com"]
}

data "aws_iam_openid_connect_provider" "github" {
  count = local.preview_enabled && !var.create_github_oidc_provider ? 1 : 0
  url   = "https://${local.github_oidc_url}"
}

locals {
  github_oidc_arn = local.preview_enabled ? (
    var.create_github_oidc_provider ? aws_iam_openid_connect_provider.github[0].arn : data.aws_iam_openid_connect_provider.github[0].arn
  ) : null
}

resource "aws_iam_role" "preview" {
  count       = local.preview_enabled ? 1 : 0
  name        = "${var.name_prefix}-preview"
  description = "Assumed by ${var.preview_repository}'s Stackspan preview workflow, on ${var.preview_default_branch} only."

  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Federated = local.github_oidc_arn }
      Action    = "sts:AssumeRoleWithWebIdentity"
      Condition = {
        StringEquals = {
          "${local.github_oidc_url}:aud" = "sts.amazonaws.com"
          # Stackspan dispatches on the default branch. A pull request's own
          # workflows run on other refs and can't assume this role.
          "${local.github_oidc_url}:sub" = "${local.preview_subject_prefix}:ref:refs/heads/${var.preview_default_branch}"
        }
      }
    }]
  })
}

resource "aws_iam_role_policy" "preview" {
  count = local.preview_enabled ? 1 : 0
  name  = "${var.name_prefix}-preview"
  role  = aws_iam_role.preview[0].id

  # Start and watch deployments of one branch of one app; nothing else.
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect   = "Allow"
      Action   = ["amplify:StartJob", "amplify:GetJob"]
      Resource = "arn:aws:amplify:${coalesce(var.preview_aws_region, var.aws_region)}:${data.aws_caller_identity.current.account_id}:apps/${var.preview_amplify_app_id}/branches/${var.preview_branch}/jobs/*"
    }]
  })
}
