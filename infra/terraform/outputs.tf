output "api_base_url" {
  description = "Base URL for the HTTP API."
  value       = aws_apigatewayv2_stage.default.invoke_url
}

output "amplify_app_id" {
  description = "Amplify app ID; connect a branch after creating the GitHub repository."
  value       = aws_amplify_app.web.id
}

output "amplify_default_domain" {
  description = "Amplify-managed domain for the app."
  value       = aws_amplify_app.web.default_domain
}

output "app_state_table" {
  description = "DynamoDB table name for application state."
  value       = aws_dynamodb_table.app_state.name
}

output "evidence_bucket" {
  description = "Private S3 bucket for release evidence."
  value       = aws_s3_bucket.evidence.bucket
}

output "api_secret_arn" {
  description = "Secrets Manager secret for the API's secret settings. Put its value with the AWS CLI (see the README)."
  value       = aws_secretsmanager_secret.api.arn
}

output "github_webhook_url" {
  description = "Set this as the GitHub App's webhook URL."
  value       = "${aws_apigatewayv2_stage.default.invoke_url}webhooks/github"
}

output "preview_role_arn" {
  description = "Set as the preview repository's STACKSPAN_PREVIEW_ROLE_ARN variable (and in Stackspan's preview target)."
  value       = local.preview_enabled ? aws_iam_role.preview[0].arn : null
}

output "work_dead_letter_queue_url" {
  description = "Tasks that failed five times. Look here if a run stops moving."
  value       = aws_sqs_queue.work_dead_letter.url
}
