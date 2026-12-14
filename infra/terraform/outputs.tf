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
