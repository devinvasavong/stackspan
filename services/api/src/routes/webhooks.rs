//! `POST /webhooks/github` (PRD FR-02) and the dashboard's view of it.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::error;
use super::policies::{authorize, storage_unavailable};
use crate::AppState;
use crate::analysis::analyze_run;
use crate::planner::plan_and_save;
use crate::queue::Task;
use crate::store::{ReceivedEvent, RunState};
use crate::webhook::{
    PullRequestDelivery, parse_pull_request, parse_workflow_run, signature_matches,
};

/// Verifies, deduplicates and applies one delivery. Anything GitHub should not
/// retry (an ignored event, a duplicate) gets a 2xx; a storage outage gets a
/// 503 so GitHub's redelivery can apply it later.
pub async fn receive(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(secret) = &state.webhook_secret else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "webhooks_not_configured",
            "Set GITHUB_WEBHOOK_SECRET on the API to accept GitHub events.",
        );
    };
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    if !signature_matches(secret, &body, header("x-hub-signature-256")) {
        return error(
            StatusCode::UNAUTHORIZED,
            "invalid_signature",
            "The delivery signature doesn't match.",
        );
    }
    let delivery = header("x-github-delivery");
    if delivery.is_empty()
        || delivery.len() > 64
        || !delivery
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return error(
            StatusCode::BAD_REQUEST,
            "missing_delivery_id",
            "X-GitHub-Delivery is missing or malformed.",
        );
    }

    match header("x-github-event") {
        "ping" => return (StatusCode::OK, Json(json!({ "status": "pong" }))).into_response(),
        "pull_request" => {}
        "workflow_run" => return workflow_run(&state, delivery, &body).await,
        other => return accepted(json!({ "status": "ignored", "event": other })),
    }
    let event = match parse_pull_request(&body) {
        Some(PullRequestDelivery::Run(event)) => *event,
        Some(PullRequestDelivery::Ignored(action)) => {
            return accepted(json!({ "status": "ignored", "action": action }));
        }
        None => {
            return error(
                StatusCode::BAD_REQUEST,
                "invalid_payload",
                "Not a pull_request payload.",
            );
        }
    };

    match state.store.record_delivery(delivery).await {
        Ok(true) => {}
        Ok(false) => return accepted(json!({ "status": "duplicate" })),
        Err(_) => return storage_unavailable(),
    }
    let received = match state.store.record_pull_request(event).await {
        Ok(received) => received,
        Err(_) => return storage_unavailable(),
    };
    let analysis = if received.new_run {
        start_run(&state, &received, delivery).await
    } else {
        "unchanged"
    };
    accepted(json!({
        "status": "recorded",
        "head_sha": received.event.head_sha,
        "superseded": received.superseded,
        "run_id": received.run_id,
        "analysis": analysis,
    }))
}

/// Analyzes a new run now, plans it when that's instant, and queues the
/// rest (a model call, dispatch). Says how far it got. `dedup` names the
/// cause, for the queue.
pub async fn start_run(state: &AppState, received: &ReceivedEvent, dedup: &str) -> &'static str {
    let Ok(Some(run)) = state
        .store
        .run(received.event.repository_id, &received.run_id)
        .await
    else {
        return "not_saved";
    };
    // A failure is saved on the run (it can be retried from the dashboard).
    let outcome = analyze_run(state.github.as_ref(), received.event.installation_id, &run).await;
    let analyzed = outcome.is_ok();
    let Ok(saved) = state
        .store
        .finish_analysis(run.repository_id, &run.id, outcome)
        .await
    else {
        return "not_saved";
    };
    if let Some(run) = &saved {
        crate::pr_check::report(state, run).await;
    }
    if !analyzed {
        return "failed";
    }
    // Policy-only planning is instant, so it happens now. A model call can
    // take seconds, and dispatch calls GitHub once per ready node: both
    // happen in a task after the caller gets its answer.
    let planned = state.planner.is_none()
        && plan_and_save(state, run.repository_id, &run.id)
            .await
            .is_ok();
    let task = Task::Advance {
        repository_id: run.repository_id,
        run_id: run.id.clone(),
    };
    state.enqueue(task, dedup).await;
    if planned { "planned" } else { "analyzed" }
}

/// A workflow run finished: find the Stackspan run that dispatched it and
/// collect its results after GitHub gets its answer.
async fn workflow_run(state: &AppState, delivery: &str, body: &[u8]) -> Response {
    let event = match parse_workflow_run(body) {
        Some(Some(event)) => event,
        Some(None) => return accepted(json!({ "status": "ignored" })),
        None => {
            return error(
                StatusCode::BAD_REQUEST,
                "invalid_payload",
                "Not a workflow_run payload.",
            );
        }
    };
    match state.store.record_delivery(delivery).await {
        Ok(true) => {}
        Ok(false) => return accepted(json!({ "status": "duplicate" })),
        Err(_) => return storage_unavailable(),
    }
    // Only an executing run waits on results, and only its own jobs' runs.
    let runs = match state.store.runs(event.repository_id).await {
        Ok(runs) => runs,
        Err(_) => return storage_unavailable(),
    };
    let Some(run) = runs.into_iter().find(|run| {
        run.status == RunState::Executing
            && run
                .jobs
                .iter()
                .any(|job| job.workflow_run_id == Some(event.workflow_run_id))
    }) else {
        return accepted(json!({ "status": "ignored", "reason": "not an Stackspan run" }));
    };
    let installation = Some(event.installation_id).filter(|id| *id != 0);
    let task = Task::Collect {
        repository_id: event.repository_id,
        run_id: run.id.clone(),
        installation_id: installation,
    };
    state.enqueue(task, delivery).await;
    let run_id = run.id;
    accepted(json!({ "status": "collecting", "run_id": run_id }))
}

fn accepted(body: serde_json::Value) -> Response {
    (StatusCode::ACCEPTED, Json(body)).into_response()
}

/// `GET /repositories/{id}/events`: whether events arrive, for connect step 5.
pub async fn last_event(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
) -> Response {
    if let Err(response) = authorize(&state, &headers, repository_id) {
        return response;
    }
    match state.store.last_event(repository_id).await {
        Ok(event) => Json(json!({
            "webhooks_configured": state.webhook_secret.is_some(),
            "last_event": event,
        }))
        .into_response(),
        Err(_) => storage_unavailable(),
    }
}
