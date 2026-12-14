variable "aws_region" {
  description = "AWS region for the hackathon environment."
  type        = string
  default     = "us-west-2"
}

variable "name_prefix" {
  description = "Short prefix for resources created by this stack."
  type        = string
  default     = "intent"

  validation {
    condition     = can(regex("^[a-z][a-z0-9-]{1,14}$", var.name_prefix))
    error_message = "Use 2-15 lowercase letters, numbers, or hyphens; start with a letter."
  }
}

variable "lambda_zip_path" {
  description = "Path to the Rust Lambda ZIP, relative to infra/terraform."
  type        = string
  default     = "../../target/lambda/intent-api/bootstrap.zip"
}

variable "web_origin" {
  description = "Allowed browser origin for local development or the deployed Amplify app."
  type        = string
  default     = "http://localhost:3000"
}
