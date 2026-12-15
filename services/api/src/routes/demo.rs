//! The public demo's routes (FR-16; see demo.rs). No session: anyone may
//! read the scenarios and their runs, and launch one within the caps.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::error;
use super::policies::storage_unavailable;
use crate::AppState;
use crate::demo::{LaunchRefusal, in_progress, latest, launch, launches_today, public, refresh};
use crate::store::is_run_id;

fn demo_off() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "demo_off",
        "Live demo runs aren't set up on this server. Recorded runs are still available.",
    )
}

/// `GET /demo`: the scenarios, each with its newest run, and today's launches.
pub async fn scenarios(State(state): State<AppState>) -> Response {
    let Some(demo) = &state.demo else {
        return Json(json!({ "available": false, "scenarios": [] })).into_response();
    };
    let Ok(runs) = state.store.runs(demo.repository_id).await else {
        return storage_unavailable();
    };
    let now = crate::dispatcher::now();
    let scenarios: Vec<_> = demo
        .scenarios
        .iter()
        .map(|(id, pull)| {
            let run = latest(&runs, *pull).cloned().map(public);
            json!({
                "id": id,
                "pull_request": pull,
                "running": run.as_ref().is_some_and(|r| in_progress(r.status)),
                "latest_run": run,
            })
        })
        .collect();
    Json(json!({
        "available": state.github.is_some(),
        "repository": demo.repository,
        "launches_today": launches_today(&runs, now),
        "launches_per_day": demo.launches_per_day,
        "resets_at": now - now % 86_400 + 86_400,
        "scenarios": scenarios,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRequest {
    scenario: String,
}

/// `POST /demo/runs` with `{"scenario": "a"}`: runs the scenario again.
pub async fn launch_run(
    State(state): State<AppState>,
    body: Result<Json<LaunchRequest>, JsonRejection>,
) -> Response {
    let Ok(Json(request)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Send {\"scenario\": \"a\"}.",
        );
    };
    match launch(&state, &request.scenario).await {
        Ok(launched) => (StatusCode::ACCEPTED, Json(launched)).into_response(),
        Err(LaunchRefusal::Off) => demo_off(),
        Err(LaunchRefusal::UnknownScenario) => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unknown_scenario",
            "There's no scenario with that id.",
        ),
        Err(LaunchRefusal::Running(run_id)) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "scenario_running",
                "message": "This scenario is already running. Watch that run; it can be launched again when it finishes.",
                "run_id": run_id,
            })),
        )
            .into_response(),
        Err(LaunchRefusal::Budget(limit)) => error(
            StatusCode::TOO_MANY_REQUESTS,
            "demo_budget",
            &format!(
                "The demo has used its {limit} live launches for today (UTC). Recorded runs are still available, and launches reset at midnight UTC."
            ),
        ),
        Err(LaunchRefusal::GitHub(message)) => {
            error(StatusCode::BAD_GATEWAY, "github_unavailable", &message)
        }
        Err(LaunchRefusal::Storage) => storage_unavailable(),
    }
}

/// `GET /demo/runs/{run_id}`: one of the demo's runs, sanitized.
pub async fn show_run(State(state): State<AppState>, Path(run_id): Path<String>) -> Response {
    let not_found = || {
        error(
            StatusCode::NOT_FOUND,
            "run_not_found",
            "There's no demo run with that id.",
        )
    };
    let Some(demo) = &state.demo else {
        return demo_off();
    };
    if !is_run_id(&run_id) {
        return not_found();
    }
    match state.store.run(demo.repository_id, &run_id).await {
        Ok(Some(run)) => Json(json!({ "run": public(refresh(&state, run).await) })).into_response(),
        Ok(None) => not_found(),
        Err(_) => storage_unavailable(),
    }
}
