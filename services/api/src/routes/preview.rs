//! Step 4 of onboarding (PRD §6.1, FR-12): the isolated preview target.
//!
//! GET  /repositories/{id}/preview-target            the saved target, a starter
//!                                                   for the form, and how the
//!                                                   repository's variables compare
//! POST /repositories/{id}/preview-target            validate and save a target
//! GET  /repositories/{id}/preview-target/variables  compare the variables again
//!
//! Stackspan stores the target and reads the repository's variables to confirm
//! the preview workflow will deploy to the same place. It never writes them:
//! the GitHub App stays read-only.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use stackspan_core::preview_target::{PRODUCTION_BRANCHES, PreviewTargetInput};

use super::policies::{authorize, bad_json, storage_unavailable};
use crate::AppState;
use crate::onboarding::check_variables;
use crate::session::OnboardingSession;
use crate::store::StoredTarget;

type Reply = Result<Response, Response>;

pub async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
) -> Reply {
    let session = authorize(&state, &headers, repository_id)?;
    let stored = state
        .store
        .preview_target(repository_id)
        .await
        .map_err(|_| storage_unavailable())?;
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-west-2".into());
    let (target, issues, variables) = match &stored {
        Some(stored) => describe(&state, &session, stored).await,
        None => (Value::Null, Value::Array(vec![]), Value::Null),
    };
    Ok(Json(json!({
        "repository": session.repository,
        "default_branch": session.default_branch,
        "target": target,
        "issues": issues,
        "variables": variables,
        "starter": PreviewTargetInput::starter(&region),
        "production_branches": PRODUCTION_BRANCHES,
    }))
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveRequest {
    target: PreviewTargetInput,
}

pub async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
    body: Result<Json<SaveRequest>, JsonRejection>,
) -> Reply {
    let session = authorize(&state, &headers, repository_id)?;
    let Json(request) = body.map_err(bad_json)?;

    let validation = request.target.validate(&session.default_branch);
    let Some(target) = validation.target else {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "invalid_target",
                "message": "Fix the highlighted fields, then save again.",
                "issues": validation.issues,
            })),
        )
            .into_response());
    };
    let stored = state
        .store
        .save_preview_target(repository_id, &target, session.login.clone())
        .await
        .map_err(|_| storage_unavailable())?;
    let (target, _, variables) = describe(&state, &session, &stored).await;
    Ok(Json(json!({
        "target": target,
        "issues": validation.issues,
        "variables": variables,
    }))
    .into_response())
}

pub async fn variables(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
) -> Reply {
    let session = authorize(&state, &headers, repository_id)?;
    let stored = state
        .store
        .preview_target(repository_id)
        .await
        .map_err(|_| storage_unavailable())?
        .ok_or_else(|| {
            super::error(
                StatusCode::NOT_FOUND,
                "no_preview_target",
                "Save a preview target first.",
            )
        })?;
    let (_, _, variables) = describe(&state, &session, &stored).await;
    Ok(Json(json!({ "variables": variables })).into_response())
}

/// The stored target as the dashboard shows it: validated again against the
/// repository's current default branch, with the derived URL, the issues, and
/// the variables check (only for a target that is still valid).
async fn describe(
    state: &AppState,
    session: &OnboardingSession,
    stored: &StoredTarget,
) -> (Value, Value, Value) {
    let validation = stored.target.validate(&session.default_branch);
    let issues = json!(validation.issues);
    let Some(target) = validation.target else {
        // Still shown, so the form can be fixed, but never checked or used.
        let mut value = json!(stored.target);
        value["preview_url"] = Value::Null;
        value["updated_by"] = json!(stored.updated_by);
        value["updated_at"] = json!(stored.updated_at);
        value["valid"] = json!(false);
        return (value, issues, Value::Null);
    };
    let mut value = json!(target);
    value["updated_by"] = json!(stored.updated_by);
    value["updated_at"] = json!(stored.updated_at);
    value["valid"] = json!(true);
    let variables = match &state.github {
        Some(github) => json!(check_variables(github, session, &target).await),
        None => json!({
            "status": "unavailable",
            "message": "The API isn't connected to a GitHub App.",
        }),
    };
    (value, issues, variables)
}
