//! Onboarding steps 1 and 2 (PRD §6.1).
//!
//! GET /github/install    sets a state cookie and redirects to GitHub.
//! GET /github/setup      is where GitHub sends the user back. It checks the state,
//!                        verifies the installation and reports its repository
//!                        scope. With exactly one repository it also starts an
//!                        onboarding session and checks the workflow templates.
//! GET /github/templates  checks the templates again for the session's repository.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{AppendHeaders, IntoResponse, Redirect, Response};
use intent_github::{
    GitHubError, InstallState, RepositoryScope, SetupAction, SetupCallback, VerifiedInstallation,
    install_url, verify_installation,
};
use serde::Serialize;
use serde_json::json;

use super::error;
use crate::AppState;
use crate::onboarding::{TemplateCheck, check_templates};
use crate::session::{OnboardingSession, SESSION_COOKIE, SESSION_LIFETIME_SECONDS, session_cookie};

const STATE_COOKIE: &str = "intent_gh_state";
/// Ten minutes to finish the install on GitHub.
const STATE_MAX_AGE_SECONDS: u32 = 600;

pub async fn start_install(State(state): State<AppState>) -> Response {
    let Some(github) = &state.github else {
        return not_configured();
    };
    let install_state = match InstallState::generate() {
        Ok(value) => value,
        Err(err) => return internal(&err),
    };
    let url = install_url(&github.config.app_slug, install_state.as_str());
    let cookie = state_cookie(
        install_state.as_str(),
        STATE_MAX_AGE_SECONDS,
        state.secure_cookies,
    );
    // A tuple of parts is a response too: headers first, then the body/redirect.
    ([(header::SET_COOKIE, cookie)], Redirect::to(url.as_str())).into_response()
}

pub async fn setup_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(callback): Query<SetupCallback>,
) -> Response {
    let Some(github) = &state.github else {
        return not_configured();
    };

    // 1. The state must match the cookie set by /github/install in this browser.
    let expected = read_cookie(&headers, STATE_COOKIE).unwrap_or_default();
    let received = callback.state.as_deref().unwrap_or_default();
    if !InstallState::matches(expected, received) {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_state",
            "This install link expired or was not started here. Start again from Connect repository.",
        );
    }
    // The state is single use: clear it whatever happens next.
    let clear = [(
        header::SET_COOKIE,
        state_cookie("", 0, state.secure_cookies),
    )];

    // 2. An organization owner still has to approve the install.
    if callback.setup_action == Some(SetupAction::Request) {
        let body = json!({
            "status": "pending_approval",
            "message": "An organization owner must approve the install. Try again once it is approved."
        });
        return (StatusCode::ACCEPTED, clear, Json(body)).into_response();
    }

    // 3. A real install carries both a code and an installation id.
    let (Some(code), Some(installation_id)) = (callback.code.as_deref(), callback.installation_id)
    else {
        let response = error(
            StatusCode::BAD_REQUEST,
            "missing_parameters",
            "GitHub did not send an authorization code. Turn on \"Request user authorization (OAuth) during installation\" in the app settings.",
        );
        return (clear, response).into_response();
    };

    // 4. Verify with GitHub and report what the installation can see.
    let response =
        match verify_installation(&github.client, &github.config, code, installation_id).await {
            Ok(verified) => {
                let clear_state = state_cookie("", 0, state.secure_cookies);
                return installed(&state, verified, clear_state).await;
            }
            Err(GitHubError::InstallationNotAccessible(_)) => error(
                StatusCode::FORBIDDEN,
                "installation_not_accessible",
                "Your GitHub account can't access this installation.",
            ),
            Err(GitHubError::OAuth(_)) => error(
                StatusCode::BAD_REQUEST,
                "authorization_failed",
                "GitHub rejected the authorization. It may have expired; start again.",
            ),
            Err(err) => {
                eprintln!("GitHub verification failed: {err}");
                error(
                    StatusCode::BAD_GATEWAY,
                    "github_unavailable",
                    "GitHub could not be reached. Try again.",
                )
            }
        };
    (clear, response).into_response()
}

/// The callback body: the verified installation plus, for a single
/// repository, the template check. `flatten` merges the installation's fields
/// into this object instead of nesting them.
#[derive(Serialize)]
struct InstallResponse {
    #[serde(flatten)]
    verified: VerifiedInstallation,
    #[serde(skip_serializing_if = "Option::is_none")]
    templates: Option<TemplateCheck>,
}

/// Step 2 runs only once step 1 produced exactly one repository.
async fn installed(
    state: &AppState,
    verified: VerifiedInstallation,
    clear_state: String,
) -> Response {
    let RepositoryScope::Single { repository } = &verified.scope else {
        let body = InstallResponse {
            verified,
            templates: None,
        };
        return (
            AppendHeaders([(header::SET_COOKIE, clear_state)]),
            Json(body),
        )
            .into_response();
    };

    let session = OnboardingSession::new(
        verified.installation.id,
        repository.id,
        repository.full_name.clone(),
        repository.default_branch.clone(),
    );
    let github = state.github.as_ref().expect("checked by the caller");
    let templates = check_templates(github, &session).await;
    let cookie = session_cookie(
        &state.session_key.encode(&session),
        SESSION_LIFETIME_SECONDS,
        state.secure_cookies,
    );
    let body = InstallResponse {
        verified,
        templates: Some(templates),
    };
    // Two cookies in one response need AppendHeaders; a plain header list would
    // keep only the last Set-Cookie.
    (
        AppendHeaders([
            (header::SET_COOKIE, clear_state),
            (header::SET_COOKIE, cookie),
        ]),
        Json(body),
    )
        .into_response()
}

/// Re-runs step 2, for example after adding the missing files.
pub async fn recheck_templates(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(github) = &state.github else {
        return not_configured();
    };
    let session =
        read_cookie(&headers, SESSION_COOKIE).and_then(|value| state.session_key.decode(value));
    let Some(session) = session else {
        return error(
            StatusCode::UNAUTHORIZED,
            "no_session",
            "Connect a repository first. Sessions last one hour.",
        );
    };
    let templates = check_templates(github, &session).await;
    Json(json!({ "repository": session.repository, "templates": templates })).into_response()
}

/// `Path=/github` keeps the cookie off every other route. `SameSite=Lax` still
/// sends it on the top-level redirect back from github.com.
fn state_cookie(value: &str, max_age: u32, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!(
        "{STATE_COOKIE}={value}; Max-Age={max_age}; Path=/github; HttpOnly; SameSite=Lax{secure}"
    )
}

/// Finds one cookie in the `Cookie` request header(s).
fn read_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

fn not_configured() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "github_not_configured",
        "The GitHub App is not configured on this server.",
    )
}

fn internal(err: &dyn std::error::Error) -> Response {
    eprintln!("internal error: {err}");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong.",
    )
}
