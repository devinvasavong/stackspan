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
use crate::webhook::{PullRequestDelivery, parse_pull_request, signature_matches};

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
    match state.store.record_pull_request(event).await {
        Ok(received) => accepted(json!({
            "status": "recorded",
            "head_sha": received.event.head_sha,
            "superseded": received.superseded,
            "run_id": received.run_id,
        })),
        Err(_) => storage_unavailable(),
    }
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
