//! Step 3 of onboarding (PRD §6.1, §11, FR-04): the release policy editor.
//!
//! GET  /session                                the connected repository, if any
//! GET  /repositories/{id}/policies             saved versions, the catalog of
//!                                              allowed names, and the repository's
//!                                              own intent.policy.yml when nothing
//!                                              is saved yet
//! POST /repositories/{id}/policies/validate    check a draft without saving
//! POST /repositories/{id}/policies             save a draft as the next version
//!
//! Every route needs the signed onboarding session, and `{id}` must be the
//! repository that session verified. Bodies must be JSON: browsers can't send
//! JSON across sites without a CORS preflight, which only the dashboard passes.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use intent_core::release_policy::{
    APPROVER_ROLES, CONDITIONS, GATEABLE_CHECKS, LIMIT_BOUNDS, PolicyDocument,
};
use serde::Deserialize;
use serde_json::json;

use super::error;
use crate::AppState;
use crate::onboarding::read_repository_policy;
use crate::session::{OnboardingSession, SESSION_COOKIE};
use crate::store::StoreError;

/// Handlers return `Result<Response, Response>`: `?` on an authorization
/// failure returns its error response straight away.
type Reply = Result<Response, Response>;

pub async fn session(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let session = current_session(&state, &headers)?;
    Ok(Json(json!({
        "repository_id": session.repository_id,
        "repository": session.repository,
        "default_branch": session.default_branch,
        "login": session.login,
        "expires_at": session.expires_at,
    }))
    .into_response())
}

pub async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
) -> Reply {
    let session = authorize(&state, &headers, repository_id)?;
    let versions = state
        .policies
        .list(repository_id)
        .await
        .map_err(|_| storage_unavailable())?;

    // Only look at the repository's file until a first version is saved.
    let repository_file = match (&state.github, versions.is_empty()) {
        (Some(github), true) => Some(read_repository_policy(github, &session).await),
        _ => None,
    };

    let limits: Vec<_> = LIMIT_BOUNDS
        .iter()
        .map(|(name, min, max)| json!({ "name": name, "min": min, "max": max }))
        .collect();
    Ok(Json(json!({
        "repository": session.repository,
        "versions": versions,
        "repository_file": repository_file,
        "starter": PolicyDocument::starter(),
        "catalog": {
            "checks": GATEABLE_CHECKS,
            "conditions": CONDITIONS,
            "approver_roles": APPROVER_ROLES,
            "limits": limits,
        },
    }))
    .into_response())
}

pub async fn validate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
    body: Result<Json<PolicyDocument>, JsonRejection>,
) -> Reply {
    authorize(&state, &headers, repository_id)?;
    let Json(document) = body.map_err(bad_json)?;
    let validation = document.validate();
    Ok(Json(json!({
        "valid": validation.policy.is_some(),
        "issues": validation.issues,
    }))
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRequest {
    /// The version the draft was based on; `null` for the first version.
    expected_version: Option<u32>,
    policy: PolicyDocument,
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(repository_id): Path<u64>,
    body: Result<Json<CreateRequest>, JsonRejection>,
) -> Reply {
    let session = authorize(&state, &headers, repository_id)?;
    let Json(request) = body.map_err(bad_json)?;

    let validation = request.policy.validate();
    let Some(policy) = validation.policy else {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "invalid_policy",
                "message": "Fix the highlighted fields, then save again.",
                "issues": validation.issues,
            })),
        )
            .into_response());
    };

    match state
        .policies
        .create(
            repository_id,
            request.expected_version,
            policy,
            session.login,
        )
        .await
    {
        Ok(stored) => Ok((
            StatusCode::CREATED,
            Json(json!({ "version": stored, "issues": validation.issues })),
        )
            .into_response()),
        Err(StoreError::Conflict { current }) => Err((
            StatusCode::CONFLICT,
            Json(json!({
                "error": "version_conflict",
                "message": "Someone saved a newer version. Reload to see it before saving.",
                "current_version": current,
            })),
        )
            .into_response()),
        Err(StoreError::Unavailable) => Err(storage_unavailable()),
    }
}

fn storage_unavailable() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
        "Saved policies can't be reached right now. Try again in a moment.",
    )
}

fn current_session(state: &AppState, headers: &HeaderMap) -> Result<OnboardingSession, Response> {
    super::github::read_cookie(headers, SESSION_COOKIE)
        .and_then(|value| state.session_key.decode(value))
        .ok_or_else(|| {
            error(
                StatusCode::UNAUTHORIZED,
                "no_session",
                "Connect a repository first. Sessions last one hour.",
            )
        })
}

/// The session must exist and belong to the repository in the URL.
fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    repository_id: u64,
) -> Result<OnboardingSession, Response> {
    let session = current_session(state, headers)?;
    if session.repository_id != repository_id {
        return Err(error(
            StatusCode::FORBIDDEN,
            "wrong_repository",
            "This session is for a different repository.",
        ));
    }
    Ok(session)
}

fn bad_json(rejection: JsonRejection) -> Response {
    let status = match rejection {
        JsonRejection::MissingJsonContentType(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": "invalid_json", "message": rejection.body_text() })),
    )
        .into_response()
}
