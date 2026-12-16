//! Onboarding steps 1 and 2 (PRD §6.1).
//!
//! GET /github/install    sets a state cookie and redirects to GitHub.
//! GET /github/connect    the same, for an app that is already installed: GitHub
//!                        only asks the user to sign in.
//! GET /github/setup      is where GitHub sends the user back. It checks the state,
//!                        lists the repositories the user gave the app, starts
//!                        an onboarding session when there's only one to connect,
//!                        and redirects to the dashboard's connect page with
//!                        `?result=` saying what happened.
//! GET /github/repositories   the repositories this browser can connect.
//! POST /github/repositories  connects one of them, or switches to it.
//! GET /github/templates  checks the templates again for the session's repository.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{AppendHeaders, IntoResponse, Redirect, Response};
use serde::Deserialize;
use serde_json::json;
use stackspan_github::{
    GitHubError, InstallState, RepositoryScope, SetupAction, SetupCallback, install_url,
    sign_in_url, user_access,
};

use super::error;
use crate::onboarding::check_templates;
use crate::session::{
    CHOICES_COOKIE, Choice, OnboardingSession, RepositoryChoices, SESSION_COOKIE, cookie,
};
use crate::{AppState, GitHub};

const STATE_COOKIE: &str = "stackspan_gh_state";
/// Ten minutes to finish the install on GitHub.
const STATE_MAX_AGE_SECONDS: u32 = 600;

pub async fn start_install(State(state): State<AppState>) -> Response {
    to_github(&state, |github, token| {
        install_url(&github.config.app_slug, token).into()
    })
}

/// Connects a repository where the app is already installed, for example after
/// the session expired or when it was installed from GitHub's own pages.
pub async fn start_connect(State(state): State<AppState>) -> Response {
    to_github(&state, |github, token| {
        sign_in_url(&github.config.client_id, token).into()
    })
}

/// Sets the state cookie and redirects to the GitHub page `url` builds from it.
fn to_github(state: &AppState, url: impl FnOnce(&GitHub, &str) -> String) -> Response {
    let Some(github) = &state.github else {
        return not_configured();
    };
    let install_state = match InstallState::generate() {
        Ok(value) => value,
        Err(err) => return internal(&err),
    };
    let url = url(github, install_state.as_str());
    let cookie = state_cookie(
        install_state.as_str(),
        STATE_MAX_AGE_SECONDS,
        state.secure_cookies,
    );
    // A tuple of parts is a response too: headers first, then the body/redirect.
    ([(header::SET_COOKIE, cookie)], Redirect::to(&url)).into_response()
}

pub async fn setup_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(callback): Query<SetupCallback>,
) -> Response {
    // The state is single use: clear it whatever happens next.
    let clear_state = state_cookie("", 0, state.secure_cookies);
    let (outcome, verified) = match &state.github {
        Some(github) => verify(github, &headers, callback).await,
        None => (Outcome::NotConfigured, None),
    };

    // Two cookies in one response need AppendHeaders; a plain header list would
    // keep only the last Set-Cookie.
    let mut cookies = vec![(header::SET_COOKIE, clear_state)];
    if let Some((choices, session)) = verified {
        let value = state.session_key.encode_choices(&choices);
        cookies.push((
            header::SET_COOKIE,
            cookie(
                CHOICES_COOKIE,
                &value,
                choices.expires_at,
                state.secure_cookies,
            ),
        ));
        cookies.extend(session_cookies(&state, session.as_ref()));
    }
    // The browser arrived here from github.com. Send it back to the dashboard,
    // which reads `result` and shows the next step.
    let back = format!(
        "{}/dashboard/repositories/connect?result={}",
        state.web_origin.to_str().unwrap_or_default(),
        outcome.code()
    );
    (AppendHeaders(cookies), Redirect::to(&back)).into_response()
}

/// Starts `session`, or ends the current one: after a new sign-in, an older
/// session may belong to someone else.
fn session_cookies(
    state: &AppState,
    session: Option<&OnboardingSession>,
) -> [(header::HeaderName, String); 2] {
    let (value, expires_at) = session.map_or((String::new(), 0), |s| {
        (state.session_key.encode(s), s.expires_at)
    });
    let secure = if state.secure_cookies { "; Secure" } else { "" };
    [
        // Delete the session cookie older versions set on /github (see read_session).
        (
            header::SET_COOKIE,
            format!("{SESSION_COOKIE}=; Max-Age=0; Path=/github; HttpOnly; SameSite=Lax{secure}"),
        ),
        (
            header::SET_COOKIE,
            cookie(SESSION_COOKIE, &value, expires_at, state.secure_cookies),
        ),
    ]
}

/// `GET /github/repositories`: what this browser can connect without signing in
/// again. Empty when the sign-in is over.
pub async fn repositories(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let choices = read_choices(&state, &headers);
    let repositories: Vec<_> = choices
        .iter()
        .flat_map(|c| &c.repositories)
        .map(|Choice(_, id, name, _)| json!({ "id": id, "repository": name }))
        .collect();
    Json(json!({
        "repositories": repositories,
        "more": choices.is_some_and(|c| c.more),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct ChooseRequest {
    repository_id: u64,
}

/// `POST /github/repositories`: starts a session for one of the choices. The id
/// comes from the browser, so it only selects from the signed list.
pub async fn choose_repository(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ChooseRequest>,
) -> Response {
    let Some(choices) = read_choices(&state, &headers) else {
        return error(
            StatusCode::UNAUTHORIZED,
            "no_session",
            "Your sign-in ended. Connect with GitHub again to choose a repository.",
        );
    };
    let Some(session) = choices.session(request.repository_id) else {
        return error(
            StatusCode::FORBIDDEN,
            "repository_not_available",
            "You can't connect that repository. Give the GitHub App access to it, then connect again.",
        );
    };
    (
        AppendHeaders(session_cookies(&state, Some(&session))),
        Json(json!({ "repository": session.repository })),
    )
        .into_response()
}

/// What the install callback found. The dashboard explains each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// One repository to connect: the session is set and step 2 is next.
    Connected,
    NotConfigured,
    InvalidState,
    PendingApproval,
    MissingCode,
    NotAccessible,
    /// Signed in, but the app isn't installed anywhere this user can see.
    NotInstalled,
    AuthorizationFailed,
    GitHubUnavailable,
    /// Several repositories: the dashboard asks which one.
    Multiple,
    /// The scope is wrong: FR-01 needs repositories chosen one by one.
    AllRepositories,
    Empty,
}

impl Outcome {
    fn code(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::NotConfigured => "github_not_configured",
            Self::InvalidState => "invalid_state",
            Self::PendingApproval => "pending_approval",
            Self::MissingCode => "missing_code",
            Self::NotAccessible => "installation_not_accessible",
            Self::NotInstalled => "not_installed",
            Self::AuthorizationFailed => "authorization_failed",
            Self::GitHubUnavailable => "github_unavailable",
            Self::AllRepositories => "all_repositories",
            Self::Multiple => "multiple_repositories",
            Self::Empty => "no_repository",
        }
    }
}

/// What to remember after a verified sign-in: every choice, and the session if
/// there was only one thing it could be.
type Verified = (RepositoryChoices, Option<OnboardingSession>);

/// Steps of the callback, in order.
async fn verify(
    github: &GitHub,
    headers: &HeaderMap,
    callback: SetupCallback,
) -> (Outcome, Option<Verified>) {
    // 1. The state must match the cookie set by /github/install in this browser.
    let expected = read_cookie(headers, STATE_COOKIE).unwrap_or_default();
    let received = callback.state.as_deref().unwrap_or_default();
    if !InstallState::matches(expected, received) {
        return (Outcome::InvalidState, None);
    }
    // 2. An organization owner still has to approve the install.
    if callback.setup_action == Some(SetupAction::Request) {
        return (Outcome::PendingApproval, None);
    }
    // 3. Verify with GitHub. An install carries a code and an installation id;
    //    a sign-in (/github/connect) carries only a code, or no code when the
    //    user declined.
    let (client, config) = (&github.client, &github.config);
    let installed = callback.installation_id;
    let access = match (callback.code.as_deref(), installed) {
        (Some(code), _) => user_access(client, config, code, installed).await,
        (None, Some(_)) => return (Outcome::MissingCode, None),
        (None, None) => return (Outcome::AuthorizationFailed, None),
    };
    let access = match access {
        Ok(access) => access,
        Err(GitHubError::InstallationNotAccessible(_)) => return (Outcome::NotAccessible, None),
        Err(GitHubError::OAuth(_)) => return (Outcome::AuthorizationFailed, None),
        Err(err) => {
            eprintln!("GitHub verification failed: {err}");
            return (Outcome::GitHubUnavailable, None);
        }
    };
    // 4. Check the repository scope: of the install the user came from (listed
    //    first), or of them all after a sign-in.
    let considered = match installed {
        Some(_) => &access.installations[..1],
        None => &access.installations[..],
    };
    let scopes = || considered.iter().map(|(_, scope)| scope);
    let mut ids = scopes().flat_map(|scope| match scope {
        RepositoryScope::Selected { repositories } => repositories.iter().map(|r| r.id).collect(),
        _ => Vec::new(),
    });
    let Some(first) = ids.next() else {
        let outcome = if considered.is_empty() {
            Outcome::NotInstalled
        } else if scopes().any(|s| *s == RepositoryScope::AllRepositories) {
            Outcome::AllRepositories
        } else {
            Outcome::Empty
        };
        return (outcome, None);
    };
    // 5. Connect it if there's only one, and ask otherwise: there's no right guess.
    let only_one = ids.next().is_none();
    let choices = RepositoryChoices::new(
        access.user.clone(),
        access.repositories().map(|(installation, r)| {
            Choice(
                installation,
                r.id,
                r.full_name.clone(),
                r.default_branch.clone(),
            )
        }),
    );
    let session = only_one.then(|| choices.session(first)).flatten();
    let outcome = if session.is_some() {
        Outcome::Connected
    } else {
        Outcome::Multiple
    };
    (outcome, Some((choices, session)))
}

/// Re-runs step 2, for example after adding the missing files.
pub async fn recheck_templates(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(github) = &state.github else {
        return not_configured();
    };
    let session = read_session(&state, &headers);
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

/// `Path=/`, because the browser may reach the API under a prefix (the
/// dashboard proxies it at `/api`), so the path it sees isn't `/github`. The
/// cookie lives minutes and is HttpOnly. `SameSite=Lax` still sends it on
/// the top-level redirect back from github.com.
fn state_cookie(value: &str, max_age: u32, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{STATE_COOKIE}={value}; Max-Age={max_age}; Path=/; HttpOnly; SameSite=Lax{secure}")
}

/// Finds one cookie in the `Cookie` request header(s).
pub(super) fn read_cookie<'a>(headers: &'a HeaderMap, name: &'a str) -> Option<&'a str> {
    cookies(headers, name).next()
}

/// Every value of a cookie. A browser can hold several with one name, set
/// with different paths, and sends the most specific path first.
fn cookies<'a>(headers: &'a HeaderMap, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(move |(key, _)| *key == name)
        .map(|(_, value)| value)
}

/// The onboarding session: the first `stackspan_session` cookie that verifies.
///
/// Older versions set it with `Path=/github`. A browser that still holds one
/// sends it ahead of the current cookie on `/github/...` requests, so taking
/// only the first value would reject a valid session.
pub(super) fn read_session(state: &AppState, headers: &HeaderMap) -> Option<OnboardingSession> {
    cookies(headers, SESSION_COOKIE).find_map(|value| state.session_key.decode(value))
}

fn read_choices(state: &AppState, headers: &HeaderMap) -> Option<RepositoryChoices> {
    cookies(headers, CHOICES_COOKIE).find_map(|value| state.session_key.decode_choices(value))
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
