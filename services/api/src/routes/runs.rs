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
use crate::analysis::analyze_run;
use crate::dispatcher::dispatch_ready;
use crate::planner::plan_and_save;
use crate::store::{RunState, is_run_id};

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

/// `POST /repositories/{id}/runs/{run_id}/analyze`: analyze again, with the
/// session's installation (fresh after a reconnect). Only a run waiting for
/// an analysis, or whose analysis failed, changes.
pub async fn analyze(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
) -> Response {
    let session = match authorize(&state, &headers, repository_id) {
        Ok(session) => session,
        Err(response) => return response,
    };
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
    let run = match state.store.run(repository_id, &run_id).await {
        Ok(Some(run)) => run,
        Ok(None) => return not_found(),
        Err(_) => return storage_unavailable(),
    };
    if !matches!(run.status, RunState::Queued | RunState::AnalysisFailed) {
        return Json(json!({ "run": run })).into_response();
    }
    let outcome = analyze_run(state.github.as_ref(), session.installation_id, &run).await;
    match state
        .store
        .finish_analysis(repository_id, &run_id, outcome)
        .await
    {
        Ok(Some(run)) => Json(json!({ "run": run })).into_response(),
        Ok(None) => not_found(),
        Err(_) => storage_unavailable(),
    }
}

/// `POST /repositories/{id}/runs/{run_id}/plan`: plans an analyzed run now.
pub async fn plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
) -> Response {
    if let Err(response) = authorize(&state, &headers, repository_id) {
        return response;
    }
    if !is_run_id(&run_id) {
        return error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        );
    }
    match plan_and_save(&state, repository_id, &run_id).await {
        Ok(Some(run)) => Json(json!({ "run": run })).into_response(),
        Ok(None) => error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        ),
        Err(_) => storage_unavailable(),
    }
}

/// `POST /repositories/{id}/runs/{run_id}/dispatch`: starts the plan's ready
/// checks with the session's installation. Safe to repeat.
pub async fn dispatch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
) -> Response {
    let session = match authorize(&state, &headers, repository_id) {
        Ok(session) => session,
        Err(response) => return response,
    };
    if !is_run_id(&run_id) {
        return error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        );
    }
    match dispatch_ready(
        &state,
        repository_id,
        &run_id,
        Some(session.installation_id),
    )
    .await
    {
        Ok(Some(run)) => Json(json!({ "run": run })).into_response(),
        Ok(None) => error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        ),
        Err(_) => storage_unavailable(),
    }
}

/// `POST /repositories/{id}/runs/{run_id}/collect`: read finished results
/// from GitHub now (FR-08), for when a webhook was missed.
pub async fn collect(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
) -> Response {
    let session = match authorize(&state, &headers, repository_id) {
        Ok(session) => session,
        Err(response) => return response,
    };
    if !is_run_id(&run_id) {
        return error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        );
    }
    match crate::collector::collect(
        &state,
        repository_id,
        &run_id,
        Some(session.installation_id),
    )
    .await
    {
        Ok(Some(run)) => Json(json!({ "run": run })).into_response(),
        Ok(None) => error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no run with that id in this repository.",
        ),
        Err(_) => storage_unavailable(),
    }
}
