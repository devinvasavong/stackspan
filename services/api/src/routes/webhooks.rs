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
use crate::collector::collect;
use crate::dispatcher::dispatch_ready;
use crate::planner::plan_and_save;
use crate::store::RunState;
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
    // A new run is analyzed now, within GitHub's wait. A failure is saved on
    // the run (it can be retried from the dashboard); the event still counts.
    let mut analysis = "unchanged";
    if received.new_run
        && let Ok(Some(run)) = state
            .store
            .run(received.event.repository_id, &received.run_id)
            .await
    {
        let outcome =
            analyze_run(state.github.as_ref(), received.event.installation_id, &run).await;
        analysis = if outcome.is_ok() {
            "analyzed"
        } else {
            "failed"
        };
        let analyzed = outcome.is_ok();
        if state
            .store
            .finish_analysis(run.repository_id, &run.id, outcome)
            .await
            .is_err()
        {
            analysis = "not_saved";
        } else if analyzed {
            // Policy-only planning is instant, so it happens now. A model call
            // can take seconds: it runs after GitHub gets its answer.
            if state.planner.is_some() {
                let state = state.clone();
                let (repository_id, run_id) = (run.repository_id, run.id.clone());
                tokio::spawn(async move {
                    if plan_and_save(&state, repository_id, &run_id).await.is_err() {
                        eprintln!("planning run {run_id} failed to save");
                    } else if dispatch_ready(&state, repository_id, &run_id, None)
                        .await
                        .is_err()
                    {
                        eprintln!("dispatching run {run_id} failed to save");
                    }
                });
            } else if plan_and_save(&state, run.repository_id, &run.id)
                .await
                .is_ok()
            {
                analysis = "planned";
                // Dispatch calls GitHub once per ready node: after the answer.
                let state = state.clone();
                let (repository_id, run_id) = (run.repository_id, run.id.clone());
                tokio::spawn(async move {
                    if dispatch_ready(&state, repository_id, &run_id, None)
                        .await
                        .is_err()
                    {
                        eprintln!("dispatching run {run_id} failed to save");
                    }
                });
            }
        }
    }
    accepted(json!({
        "status": "recorded",
        "head_sha": received.event.head_sha,
        "superseded": received.superseded,
        "run_id": received.run_id,
        "analysis": analysis,
    }))
}

/// A workflow run finished: find the Intent run that dispatched it and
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
        return accepted(json!({ "status": "ignored", "reason": "not an Intent run" }));
    };
    let state = state.clone();
    let run_id = run.id.clone();
    let installation = Some(event.installation_id).filter(|id| *id != 0);
    tokio::spawn(async move {
        if collect(&state, event.repository_id, &run.id, installation)
            .await
            .is_err()
        {
            eprintln!("collecting results for run {} failed to save", run.id);
        }
    });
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
