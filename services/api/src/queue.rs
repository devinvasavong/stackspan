//! Work that happens after a webhook is answered: planning with a model,
//! dispatching checks, collecting results.
//!
//! On Lambda an instance can freeze as soon as the response is sent, so work
//! started with `tokio::spawn` may stop partway. Deployed, the API puts each
//! task on an SQS FIFO queue instead, and the worker (the same binary, started
//! with `STACKSPAN_ROLE=worker`) runs it. Locally and in tests, with no queue
//! configured, tasks run in this process after the response, as before.
//!
//! Every task is a step of the run's state machine that does nothing when the
//! run isn't in the state it expects (`plan_and_save` needs `analyzed`,
//! `dispatch_ready` claims the run with a conditional write, `collect` needs
//! `executing`). So a task delivered twice, or retried after a failure, is safe.

use aws_lambda_events::event::sqs::{BatchItemFailure, SqsBatchResponse, SqsEvent};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::collector::collect;
use crate::dispatcher::dispatch_ready;
use crate::planner::plan_and_save;
use crate::store::StoreError;

/// One unit of work for a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "task", rename_all = "snake_case")]
pub enum Task {
    /// Plan an analyzed run (a model call can take seconds), then dispatch
    /// the checks that are ready. Either step is skipped if already done.
    Advance { repository_id: u64, run_id: String },
    /// Read finished workflow runs from GitHub, and start what they unblock.
    Collect {
        repository_id: u64,
        run_id: String,
        installation_id: Option<u64>,
    },
    /// Show the run's state as a check on its pull request (pr_check.rs).
    Report {
        repository_id: u64,
        run_id: String,
        pull_request: u64,
    },
}

impl Task {
    fn run_id(&self) -> &str {
        match self {
            Task::Advance { run_id, .. }
            | Task::Collect { run_id, .. }
            | Task::Report { run_id, .. } => run_id,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Task::Advance { .. } => "advance",
            Task::Collect { .. } => "collect",
            Task::Report { .. } => "report",
        }
    }

    /// Tasks of one group run one at a time, in order. Reports have their own
    /// per pull request, so one that fails never holds up a run.
    fn group(&self) -> String {
        match self {
            Task::Advance { run_id, .. } | Task::Collect { run_id, .. } => run_id.clone(),
            Task::Report {
                repository_id,
                pull_request,
                ..
            } => format!("check-{repository_id}-{pull_request}"),
        }
    }
}

/// Runs a task to completion. An error means nothing was lost but the result
/// couldn't be saved, so the task should be tried again.
pub async fn run(state: &AppState, task: &Task) -> Result<(), StoreError> {
    match task {
        Task::Advance {
            repository_id,
            run_id,
        } => {
            plan_and_save(state, *repository_id, run_id).await?;
            dispatch_ready(state, *repository_id, run_id, None).await?;
        }
        Task::Collect {
            repository_id,
            run_id,
            installation_id,
        } => {
            collect(state, *repository_id, run_id, *installation_id).await?;
        }
        Task::Report {
            repository_id,
            run_id,
            ..
        } => crate::pr_check::publish(state, *repository_id, run_id).await?,
    }
    Ok(())
}

/// Where tasks go.
pub enum Queue {
    /// Run in this process after the response: local development and tests.
    InProcess,
    /// An SQS FIFO queue, one message group per run, so a run's tasks never
    /// overlap and arrive in order (reports: one per pull request).
    Sqs {
        client: aws_sdk_sqs::Client,
        url: String,
    },
}

impl Queue {
    /// `STACKSPAN_QUEUE_URL` names the queue; without it, tasks run in process.
    pub async fn from_env(on_lambda: bool) -> Self {
        match std::env::var("STACKSPAN_QUEUE_URL")
            .ok()
            .filter(|u| !u.is_empty())
        {
            Some(url) => {
                let config = aws_config::load_from_env().await;
                println!("background work: SQS queue {url}");
                Queue::Sqs {
                    client: aws_sdk_sqs::Client::new(&config),
                    url,
                }
            }
            None => {
                if on_lambda {
                    eprintln!(
                        "background work: in process. Set STACKSPAN_QUEUE_URL: on Lambda this work can stop when the response is sent"
                    );
                } else {
                    println!("background work: in process (set STACKSPAN_QUEUE_URL to use SQS)");
                }
                Queue::InProcess
            }
        }
    }
}

impl AppState {
    /// Hands a task to the queue. `dedup` must be unique per cause (a GitHub
    /// delivery id, for instance): SQS drops a second message with the same
    /// one within five minutes. If the queue can't take it, the task runs here
    /// instead; the dashboard's polling recovers it if this instance freezes.
    pub async fn enqueue(&self, task: Task, dedup: &str) {
        if let Queue::Sqs { client, url } = &self.queue {
            let body = serde_json::to_string(&task).expect("a task serializes");
            let sent = client
                .send_message()
                .queue_url(url)
                .message_body(body)
                .message_group_id(task.group())
                .message_deduplication_id(dedup_id(dedup, task.kind()))
                .send()
                .await;
            match sent {
                Ok(_) => return,
                Err(err) => eprintln!(
                    "queueing {} for run {} failed, running it here: {}",
                    task.kind(),
                    task.run_id(),
                    aws_sdk_sqs::error::DisplayErrorContext(&err)
                ),
            }
        }
        let state = self.clone();
        tokio::spawn(async move {
            if run(&state, &task).await.is_err() {
                eprintln!("{} for run {} failed to save", task.kind(), task.run_id());
            }
        });
    }
}

/// SQS allows 128 characters of letters, digits and punctuation.
fn dedup_id(cause: &str, kind: &str) -> String {
    let cleaned: String = cause
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_ascii_punctuation())
        .take(100)
        .collect();
    format!("{cleaned}:{kind}")
}

/// The worker Lambda's handler. A message that isn't a task is logged and
/// dropped (retrying can't fix it); a task that fails is reported back so
/// SQS delivers it again, and after five tries moves it to the dead-letter
/// queue.
pub async fn handle(state: &AppState, event: SqsEvent) -> SqsBatchResponse {
    let mut failures = Vec::new();
    for record in event.records {
        let id = record.message_id.unwrap_or_default();
        let task = match record.body.as_deref().map(serde_json::from_str::<Task>) {
            Some(Ok(task)) => task,
            _ => {
                eprintln!("message {id} is not a task; dropped");
                continue;
            }
        };
        if run(state, &task).await.is_err() {
            eprintln!(
                "{} for run {} failed to save; SQS will retry it",
                task.kind(),
                task.run_id()
            );
            failures.push(BatchItemFailure {
                item_identifier: id,
            });
        }
    }
    SqsBatchResponse {
        batch_item_failures: failures,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use aws_lambda_events::event::sqs::SqsMessage;
    use axum::http::HeaderValue;
    use wiremock::matchers::{header, method};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::Inner;
    use crate::session::SessionKey;

    fn state(queue: Queue) -> AppState {
        AppState(Arc::new(Inner {
            github: None,
            secure_cookies: true,
            session_key: SessionKey::new(&[7u8; 32]).unwrap(),
            store: Default::default(),
            web_origin: HeaderValue::from_static("http://localhost:3000"),
            webhook_secret: None,
            planner: None,
            queue,
            limits: Default::default(),
            demo: None,
            evidence: None,
        }))
    }

    #[tokio::test]
    async fn sends_one_message_per_task_grouped_by_run() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(header("x-amz-target", "AmazonSQS.SendMessage"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "application/x-amz-json-1.0")
                    .set_body_string(r#"{"MessageId":"m-1"}"#),
            )
            .expect(1)
            .mount(&server)
            .await;
        let config = aws_sdk_sqs::Config::builder()
            .behavior_version(aws_sdk_sqs::config::BehaviorVersion::latest())
            .region(aws_sdk_sqs::config::Region::new("us-east-1"))
            .credentials_provider(aws_sdk_sqs::config::Credentials::new(
                "test", "test", None, None, "test",
            ))
            .endpoint_url(server.uri())
            .build();
        let url = format!("{}/123456789012/stackspan-work.fifo", server.uri());
        let state = state(Queue::Sqs {
            client: aws_sdk_sqs::Client::from_conf(config),
            url: url.clone(),
        });
        let task = Task::Advance {
            repository_id: 7,
            run_id: "1797283000000-3f9c2a1".into(),
        };
        state.enqueue(task.clone(), "delivery-1").await;

        let requests = server.received_requests().await.unwrap();
        let sent: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
        assert_eq!(sent["QueueUrl"], url);
        assert_eq!(sent["MessageGroupId"], "1797283000000-3f9c2a1");
        assert_eq!(sent["MessageDeduplicationId"], "delivery-1:advance");
        let body: Task = serde_json::from_str(sent["MessageBody"].as_str().unwrap()).unwrap();
        assert_eq!(body, task);
    }

    #[tokio::test]
    async fn the_worker_drops_what_isnt_a_task_and_finishes_the_rest() {
        let message = |id: &str, body: &str| SqsMessage {
            message_id: Some(id.into()),
            body: Some(body.into()),
            ..Default::default()
        };
        let event = SqsEvent {
            records: vec![
                message("a", "not json"),
                // A run that no longer exists: nothing to do, and nothing to retry.
                message(
                    "b",
                    r#"{"task":"collect","repository_id":7,"run_id":"1797283000000-3f9c2a1","installation_id":null}"#,
                ),
            ],
        };
        let response = handle(&state(Queue::InProcess), event).await;
        assert!(response.batch_item_failures.is_empty());
    }

    #[test]
    fn tasks_are_tagged_json() {
        let task = Task::Collect {
            repository_id: 7,
            run_id: "1797283000000-3f9c2a1".into(),
            installation_id: Some(42),
        };
        let json = serde_json::to_value(&task).unwrap();
        assert_eq!(json["task"], "collect");
        assert_eq!(json["installation_id"], 42);
        assert_eq!(serde_json::from_value::<Task>(json).unwrap(), task);
    }

    #[test]
    fn dedup_ids_fit_sqs() {
        let id = dedup_id(&"é a".repeat(100), "advance");
        assert!(id.len() <= 128);
        assert!(id.chars().all(|c| c.is_ascii_graphic()));
        assert_eq!(
            dedup_id("72d3162e-cc78-11e3-81ab-4c9367dc0958", "collect"),
            "72d3162e-cc78-11e3-81ab-4c9367dc0958:collect"
        );
    }
}
