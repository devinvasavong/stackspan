//! `GET /repositories/{id}/runs` and `/runs/{run_id}` (PRD §11): runs created
//! from pull request events, for the connected repository only.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::error;
use super::policies::{authorize, storage_unavailable};
use crate::AppState;
use crate::store::is_run_id;

pub async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
) -> Response {
    let session = match authorize(&state, &headers, repository_id) {
        Ok(session) => session,
        Err(response) => return response,
    };
    match state.store.runs(repository_id).await {
        Ok(runs) => Json(json!({ "repository": session.repository, "runs": runs })).into_response(),
        Err(_) => storage_unavailable(),
    }
}

pub async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
) -> Response {
    if let Err(response) = authorize(&state, &headers, repository_id) {
        return response;
    }
    let not_found = || {
        error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        )
    };
    if !is_run_id(&run_id) {
        return not_found();
    }
    match state.store.run(repository_id, &run_id).await {
        Ok(Some(run)) => Json(json!({ "run": run })).into_response(),
        Ok(None) => not_found(),
        Err(_) => storage_unavailable(),
    }
}
