resource "aws_dynamodb_table" "app_state" {
  name         = "${var.name_prefix}-app-state"
  billing_mode = "PAY_PER_REQUEST"
  hash_key     = "pk"
  range_key    = "sk"

  attribute {
    name = "pk"
    type = "S"
  }

  attribute {
    name = "sk"
    type = "S"
  }

  # Webhook delivery receipts expire after seven days.
  ttl {
    attribute_name = "expires_at"
    enabled        = true
  }

  point_in_time_recovery {
    enabled = true
  }

  server_side_encryption {
    enabled = true
  }
}

resource "aws_s3_bucket" "evidence" {
  bucket_prefix = "${var.name_prefix}-evidence-"
}

resource "aws_s3_bucket_public_access_block" "evidence" {
  bucket                  = aws_s3_bucket.evidence.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_versioning" "evidence" {
  bucket = aws_s3_bucket.evidence.id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_server_side_encryption_configuration" "evidence" {
  bucket = aws_s3_bucket.evidence.id

  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "AES256"
    }
  }
}

data "aws_caller_identity" "current" {}

# The API's secret settings, one JSON object. Terraform creates only the
# empty secret: the values are put with the AWS CLI (see the README), so they
# never appear in Terraform state or variables.
resource "aws_secretsmanager_secret" "api" {
  # A prefix, not a fixed name: a deleted secret keeps its name for the
  # recovery window, and a fixed name would block the next apply.
  name_prefix             = "${var.name_prefix}/api-"
  description             = "Stackspan API secrets: GitHub App client secret and private key, webhook secret, session secret."
  recovery_window_in_days = 7
}

resource "aws_iam_role" "api" {
  name = "${var.name_prefix}-api"

  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect = "Allow"
      Principal = {
        Service = "lambda.amazonaws.com"
      }
      Action = "sts:AssumeRole"
    }]
  })
}

resource "aws_cloudwatch_log_group" "api" {
  name              = "/aws/lambda/${var.name_prefix}-api"
  retention_in_days = 14
}

resource "aws_iam_role_policy" "api" {
  name = "${var.name_prefix}-api-access"
  role = aws_iam_role.api.id

  policy = jsonencode({
    Version = "2012-10-17"
    Statement = concat([
      {
        Effect = "Allow"
        Action = [
          "logs:CreateLogStream",
          "logs:PutLogEvents"
        ]
        Resource = [
          "${aws_cloudwatch_log_group.api.arn}:*",
          "${aws_cloudwatch_log_group.worker.arn}:*"
        ]
      },
      {
        # The API queues work; the worker (same role) receives it.
        Effect = "Allow"
        Action = [
          "sqs:SendMessage",
          "sqs:ReceiveMessage",
          "sqs:DeleteMessage",
          "sqs:ChangeMessageVisibility",
          "sqs:GetQueueAttributes"
        ]
        Resource = aws_sqs_queue.work.arn
      },
      {
        Effect = "Allow"
        Action = [
          "dynamodb:GetItem",
          "dynamodb:PutItem",
          "dynamodb:Query",
          "dynamodb:UpdateItem"
        ]
        Resource = [
          aws_dynamodb_table.app_state.arn,
          "${aws_dynamodb_table.app_state.arn}/index/*"
        ]
      },
      {
        Effect = "Allow"
        Action = [
          "s3:GetObject",
          "s3:PutObject"
        ]
        Resource = "${aws_s3_bucket.evidence.arn}/*"
      },
      {
        Effect   = "Allow"
        Action   = ["secretsmanager:GetSecretValue"]
        Resource = aws_secretsmanager_secret.api.arn
      }
      ],
      # Plan generation: only when a model is configured. Cross-region
      # inference profiles (ids like "us.anthropic…") route to the model in
      # several regions, so both resource kinds are needed.
      var.bedrock_model_id == "" ? [] : [{
        Effect = "Allow"
        Action = ["bedrock:InvokeModel"]
        Resource = [
          "arn:aws:bedrock:*::foundation-model/*",
          "arn:aws:bedrock:*:${data.aws_caller_identity.current.account_id}:inference-profile/*"
        ]
      }]
    )
  })
}

# The API and its queue worker run the same binary with the same settings;
# the worker adds STACKSPAN_ROLE=worker (worker.tf).
locals {
  api_environment = {
    APP_STATE_TABLE       = aws_dynamodb_table.app_state.name
    EVIDENCE_BUCKET       = aws_s3_bucket.evidence.bucket
    APP_ENV               = "hackathon"
    STACKSPAN_SECRETS_ARN = aws_secretsmanager_secret.api.arn
    GITHUB_APP_SLUG       = var.github_app_slug
    GITHUB_CLIENT_ID      = var.github_client_id
    WEB_ORIGIN            = var.web_origin
    BEDROCK_MODEL_ID      = var.bedrock_model_id
    STACKSPAN_QUEUE_URL   = aws_sqs_queue.work.url

    # The public demo (services/api/src/demo.rs). An empty repository turns it off.
    STACKSPAN_DEMO_REPOSITORY       = var.demo_repository
    STACKSPAN_DEMO_REPOSITORY_ID    = var.demo_repository_id
    STACKSPAN_DEMO_PULLS            = var.demo_pulls
    STACKSPAN_DEMO_LAUNCHES_PER_DAY = tostring(var.demo_launches_per_day)
  }
}

resource "aws_lambda_function" "api" {
  function_name    = "${var.name_prefix}-api"
  role             = aws_iam_role.api.arn
  runtime          = "provided.al2023"
  handler          = "bootstrap"
  architectures    = ["arm64"]
  filename         = var.lambda_zip_path
  source_code_hash = filebase64sha256(var.lambda_zip_path)
  # API Gateway answers after 30 seconds at most; the planner's Bedrock call
  # is capped at 25.
  timeout     = 30
  memory_size = 256

  environment {
    variables = local.api_environment
  }

  depends_on = [aws_iam_role_policy.api]
}

resource "aws_apigatewayv2_api" "http" {
  name          = "${var.name_prefix}-http"
  protocol_type = "HTTP"

  # The dashboard sends the session cookie (credentials: "include"), so the
  # origin must be exact and credentials allowed.
  cors_configuration {
    allow_origins     = [var.web_origin]
    allow_methods     = ["GET", "POST", "OPTIONS"]
    allow_headers     = ["authorization", "content-type"]
    allow_credentials = true
    max_age           = 300
  }
}

resource "aws_apigatewayv2_integration" "api" {
  api_id                 = aws_apigatewayv2_api.http.id
  integration_type       = "AWS_PROXY"
  integration_uri        = aws_lambda_function.api.invoke_arn
  integration_method     = "POST"
  payload_format_version = "2.0"
}

resource "aws_apigatewayv2_route" "default" {
  api_id    = aws_apigatewayv2_api.http.id
  route_key = "$default"
  target    = "integrations/${aws_apigatewayv2_integration.api.id}"
}

resource "aws_apigatewayv2_stage" "default" {
  api_id      = aws_apigatewayv2_api.http.id
  name        = "$default"
  auto_deploy = true

  # A ceiling on what a flood of requests can cost: the server caps checks
  # and model calls, but not requests. Over the limit, callers get a 429.
  default_route_settings {
    throttling_rate_limit  = var.api_throttle_rate_limit
    throttling_burst_limit = var.api_throttle_burst_limit
  }
}

resource "aws_lambda_permission" "api_gateway" {
  statement_id  = "AllowHttpApiInvoke"
  action        = "lambda:InvokeFunction"
  function_name = aws_lambda_function.api.function_name
  principal     = "apigateway.amazonaws.com"
  source_arn    = "${aws_apigatewayv2_api.http.execution_arn}/*/*"
}

resource "aws_amplify_app" "web" {
  name                     = "${var.name_prefix}-web"
  platform                 = "WEB_COMPUTE"
  enable_branch_auto_build = false
  build_spec               = file("${path.module}/amplify.yml")

  environment_variables = {
    # The dashboard proxies the API at /api (apps/web/next.config.ts), so
    # the session cookie stays on the dashboard's own site.
    STACKSPAN_API_URL       = aws_apigatewayv2_stage.default.invoke_url
    NEXT_TELEMETRY_DISABLED = "1"
  }
}
