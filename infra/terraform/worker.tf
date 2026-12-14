# Work after a webhook's answer (planning with a model, dispatching checks,
# collecting results) goes through this queue, so it can't be cut off when
# the API's Lambda instance freezes after responding (services/api/src/queue.rs).
#
# FIFO, one message group per run: a run's tasks never overlap and arrive in
# order. Every task is safe to run twice, so retries are harmless.

locals {
  # The Bedrock call is capped at 25 seconds; dispatch and collection make a
  # few GitHub calls per check. SQS hides a message for six times the
  # function's timeout while it's being worked on, as AWS recommends.
  worker_timeout = 120
}

resource "aws_sqs_queue" "work_dead_letter" {
  name                      = "${var.name_prefix}-work-dead-letter.fifo"
  fifo_queue                = true
  message_retention_seconds = 1209600 # 14 days, to look at what failed.
  sqs_managed_sse_enabled   = true
}

resource "aws_sqs_queue" "work" {
  name                       = "${var.name_prefix}-work.fifo"
  fifo_queue                 = true
  visibility_timeout_seconds = local.worker_timeout * 6
  message_retention_seconds  = 86400 # A day: older work is stale anyway.
  sqs_managed_sse_enabled    = true

  # After five failed tries a task moves aside, so it can't block its run's
  # later tasks forever. The dashboard's Dispatch button and polling recover
  # the run.
  redrive_policy = jsonencode({
    deadLetterTargetArn = aws_sqs_queue.work_dead_letter.arn
    maxReceiveCount     = 5
  })
}

resource "aws_cloudwatch_log_group" "worker" {
  name              = "/aws/lambda/${var.name_prefix}-worker"
  retention_in_days = 14
}

resource "aws_lambda_function" "worker" {
  function_name    = "${var.name_prefix}-worker"
  role             = aws_iam_role.api.arn
  runtime          = "provided.al2023"
  handler          = "bootstrap"
  architectures    = ["arm64"]
  filename         = var.lambda_zip_path
  source_code_hash = filebase64sha256(var.lambda_zip_path)
  timeout          = local.worker_timeout
  memory_size      = 256

  environment {
    variables = merge(local.api_environment, { STACKSPAN_ROLE = "worker" })
  }

  depends_on = [aws_iam_role_policy.api, aws_cloudwatch_log_group.worker]
}

resource "aws_lambda_event_source_mapping" "work" {
  event_source_arn = aws_sqs_queue.work.arn
  function_name    = aws_lambda_function.worker.arn
  # One task per invocation: a failure retries only that task, and a FIFO
  # group's order is kept without bookkeeping.
  batch_size              = 1
  function_response_types = ["ReportBatchItemFailures"]

  scaling_config {
    maximum_concurrency = 5
  }
}
