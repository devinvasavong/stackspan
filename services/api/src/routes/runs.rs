//! `GET /repositories/{id}/runs` and `/runs/{run_id}` (PRD §11): runs created
//! from pull request events, for the connected repository only.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::error;
use super::policies::{authorize, bad_json, storage_unavailable};
use crate::AppState;
use crate::analysis::analyze_run;
use crate::dispatcher::dispatch_ready;
use crate::planner::plan_and_save;
use crate::release::{DecisionRequest, Refusal, decide as record_decision, manifest_bytes};
use crate::store::{RunState, is_run_id};

/// `GET /repositories/{id}/usage`: the server's operational limits and how
/// much of each the repository is using (FR-17). Days are UTC.
pub async fn usage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
) -> Response {
    use crate::limits::{checks_today, is_active, model_calls_today};
    if let Err(response) = authorize(&state, &headers, repository_id) {
        return response;
    }
    let Ok(runs) = state.store.runs(repository_id).await else {
        return storage_unavailable();
    };
    let now = crate::dispatcher::now();
    let waiting = runs
        .iter()
        .filter(|r| r.status == RunState::Planned && r.waiting.is_some())
        .count();
    Json(json!({
        "limits": state.limits,
        "usage": {
            "active_runs": runs.iter().filter(|r| is_active(r.status)).count(),
            "waiting_runs": waiting,
            "checks_today": checks_today(&runs, now),
            "model_calls_today": model_calls_today(&runs, now),
            "model_enabled": state.planner.is_some(),
            "resets_at": now - now % 86_400 + 86_400,
        },
    }))
    .into_response()
}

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
        Ok(Some(run)) => {
            crate::pr_check::report(&state, &run).await;
            Json(json!({ "run": run })).into_response()
        }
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

/// `POST /repositories/{id}/runs/{run_id}/decision`: a maintainer approves
/// or rejects the run (FR-13). See `release.rs` for what is checked.
pub async fn decide(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
    body: Result<Json<DecisionRequest>, JsonRejection>,
) -> Response {
    let session = match authorize(&state, &headers, repository_id) {
        Ok(session) => session,
        Err(response) => return response,
    };
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return bad_json(rejection),
    };
    if !is_run_id(&run_id) {
        return run_not_found();
    }
    let action = if request.approve { "approve" } else { "reject" };
    match record_decision(&state, &session, repository_id, &run_id, request).await {
        Ok(run) => {
            crate::pr_check::report(&state, &run).await;
            let run = crate::release::archive_manifest(&state, repository_id, run).await;
            Json(json!({ "run": run })).into_response()
        }
        Err(refusal) => {
            // A refused decision is part of the run's history (FR-15).
            let reason = match &refusal {
                Refusal::NotDecidable(m) | Refusal::Changed(m) | Refusal::NotMaintainer(m) => {
                    Some(m.clone())
                }
                Refusal::Blocked(blockers) => Some(format!(
                    "The release gate isn't satisfied: {}",
                    blockers.join("; ")
                )),
                _ => None,
            };
            if let Some(reason) = reason {
                refused(
                    &state,
                    repository_id,
                    &run_id,
                    &session.login,
                    action,
                    reason,
                )
                .await;
            }
            decision_refusal(refusal)
        }
    }
}

fn decision_refusal(refusal: Refusal) -> Response {
    match refusal {
        Refusal::NotFound => run_not_found(),
        Refusal::NotDecidable(message) => {
            error(StatusCode::CONFLICT, "not_awaiting_decision", &message)
        }
        Refusal::Changed(message) => error(StatusCode::CONFLICT, "run_changed", &message),
        Refusal::NotMaintainer(message) => {
            error(StatusCode::FORBIDDEN, "not_a_maintainer", &message)
        }
        Refusal::Blocked(blockers) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "gate_blocked",
                "message": "The release gate isn't satisfied, so this run can't be approved.",
                "blockers": blockers,
            })),
        )
            .into_response(),
        Refusal::Invalid(message) => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_decision",
            &message,
        ),
        Refusal::GitHub(message) => error(StatusCode::BAD_GATEWAY, "github_unavailable", &message),
        Refusal::Storage => storage_unavailable(),
    }
}

/// `GET /repositories/{id}/runs/{run_id}/manifest`: the release-ready
/// manifest (FR-14), byte for byte what its digest covers. Only while the
/// run is release-ready: a newer commit supersedes the approval.
pub async fn manifest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
) -> Response {
    if let Err(response) = authorize(&state, &headers, repository_id) {
        return response;
    }
    if !is_run_id(&run_id) {
        return run_not_found();
    }
    let run = match state.store.run(repository_id, &run_id).await {
        Ok(Some(run)) => run,
        Ok(None) => return run_not_found(),
        Err(_) => return storage_unavailable(),
    };
    // Not stored in the evidence bucket yet (S3 was down at approval): try again.
    let run = if run.status == RunState::ReleaseReady
        && run.decision.as_ref().is_some_and(|d| d.archive.is_none())
    {
        crate::release::archive_manifest(&state, repository_id, run).await
    } else {
        run
    };
    let decision = run
        .decision
        .as_ref()
        .filter(|_| run.status == RunState::ReleaseReady);
    let Some((manifest, digest)) =
        decision.and_then(|d| d.manifest.as_ref().zip(d.manifest_digest.as_ref()))
    else {
        return error(
            StatusCode::NOT_FOUND,
            "no_manifest",
            "Only a release-ready run has a manifest.",
        );
    };
    let name = format!(
        "attachment; filename=\"stackspan-release-pr{}-{}.json\"",
        run.number,
        &run.head_sha[..run.head_sha.len().min(7)]
    );
    let mut response = manifest_bytes(manifest).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(value) = HeaderValue::from_str(&name) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    if let Ok(value) = HeaderValue::from_str(digest) {
        headers.insert("x-stackspan-manifest-digest", value);
    }
    response
}

fn run_not_found() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "run_not_found",
        "There's no run with that id in this repository.",
    )
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryRequest {
    node_id: String,
}

/// `POST /repositories/{id}/runs/{run_id}/retry`: another attempt of one
/// check after an infrastructure or configuration failure (FR-10).
pub async fn retry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((repository_id, run_id)): Path<(u64, String)>,
    body: Result<Json<RetryRequest>, JsonRejection>,
) -> Response {
    use crate::collector::RetryRefusal;

    let session = match authorize(&state, &headers, repository_id) {
        Ok(session) => session,
        Err(response) => return response,
    };
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => return bad_json(rejection),
    };
    if !is_run_id(&run_id) {
        return run_not_found();
    }
    match crate::collector::retry(
        &state,
        repository_id,
        &run_id,
        &request.node_id,
        &session.login,
        session.installation_id,
    )
    .await
    {
        Ok(run) => Json(json!({ "run": run })).into_response(),
        Err(RetryRefusal::NotFound) => run_not_found(),
        Err(RetryRefusal::NotRetryable(message)) => {
            let action = format!("retry {}", request.node_id);
            refused(
                &state,
                repository_id,
                &run_id,
                &session.login,
                &action,
                message.clone(),
            )
            .await;
            error(StatusCode::CONFLICT, "not_retryable", &message)
        }
        Err(RetryRefusal::Storage) => storage_unavailable(),
    }
}

/// Records a refused request in the run's history. Best effort: the refusal
/// stands even if it can't be recorded.
async fn refused(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    login: &str,
    action: &str,
    reason: String,
) {
    use crate::audit::{EventKind, RunEvent};
    let event = RunEvent::new(
        crate::dispatcher::now(),
        Some(login.to_owned()),
        EventKind::Refused {
            action: action.chars().take(80).collect(),
            reason,
        },
    );
    if let Err(err) = state.store.append_event(repository_id, run_id, event).await {
        eprintln!("audit: couldn't record a refusal: {err:?}");
    }
}
