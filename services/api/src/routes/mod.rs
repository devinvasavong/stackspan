mod github;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

use crate::AppState;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/github/install", get(github::start_install))
        .route("/github/setup", get(github::setup_callback))
        .route("/github/templates", get(github::recheck_templates))
        .fallback(not_found)
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "service": "intent-api" }))
}

async fn not_found() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "not_found",
        "No route matches this path.",
    )
}

/// Every error response has the same JSON shape: `{ "error", "message" }`.
pub fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use super::router;
    use crate::session::{OnboardingSession, SessionKey};
    use crate::{AppState, GitHub, Inner};
    use intent_github::{AppPrivateKey, GitHubAppConfig, GitHubClient, Secret};

    fn session_key() -> SessionKey {
        SessionKey::new(&[7u8; 32]).unwrap()
    }

    fn app(configured: bool) -> axum::Router {
        app_with(configured.then(|| GitHubClient::new().unwrap()))
    }

    /// `client` decides which GitHub the app talks to: the real one or a mock.
    fn app_with(client: Option<GitHubClient>) -> axum::Router {
        let github = client.map(|client| GitHub {
            config: GitHubAppConfig {
                app_slug: "intent-dev".into(),
                client_id: "Iv1.test".into(),
                client_secret: Secret::new("test-secret"),
                private_key: AppPrivateKey::from_pem(include_bytes!(
                    "../../../../crates/intent-github/tests/fixtures/test-app-key.pem"
                ))
                .unwrap(),
            },
            client,
        });
        router(AppState(Arc::new(Inner {
            github,
            secure_cookies: true,
            session_key: session_key(),
        })))
    }

    async fn get(app: axum::Router, uri: &str, cookie: Option<&str>) -> axum::response::Response {
        let mut request = Request::get(uri);
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        app.oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn health_is_ok() {
        let response = get(app(false), "/health", None).await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn install_redirects_to_github_with_a_state_cookie() {
        let response = get(app(true), "/github/install", None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);

        let location = response.headers()[header::LOCATION].to_str().unwrap();
        assert!(
            location.starts_with("https://github.com/apps/intent-dev/installations/new?state=")
        );

        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        let state = location.split("state=").nth(1).unwrap();
        assert!(cookie.starts_with(&format!("intent_gh_state={state};")));
        assert!(
            cookie.contains("HttpOnly")
                && cookie.contains("Secure")
                && cookie.contains("SameSite=Lax")
        );
    }

    #[tokio::test]
    async fn install_is_unavailable_until_configured() {
        let response = get(app(false), "/github/install", None).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn callback_rejects_a_missing_or_wrong_state() {
        let uri = "/github/setup?code=c&installation_id=1&setup_action=install&state=abc";
        let missing = get(app(true), uri, None).await;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);

        let wrong = get(app(true), uri, Some("intent_gh_state=xyz")).await;
        assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn callback_reports_a_pending_org_approval() {
        let uri = "/github/setup?setup_action=request&state=abc";
        let response = get(app(true), uri, Some("intent_gh_state=abc")).await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn templates_need_a_valid_session() {
        let none = get(app(true), "/github/templates", None).await;
        assert_eq!(none.status(), StatusCode::UNAUTHORIZED);

        let forged = get(
            app(true),
            "/github/templates",
            Some("intent_session=abc.def"),
        )
        .await;
        assert_eq!(forged.status(), StatusCode::UNAUTHORIZED);

        // Signed with a different key: rejected too.
        let other = SessionKey::new(&[9u8; 32]).unwrap();
        let session = OnboardingSession::new(1, 2, "octo/storefront".into(), "main".into());
        let cookie = format!("intent_session={}", other.encode(&session));
        let wrong_key = get(app(true), "/github/templates", Some(&cookie)).await;
        assert_eq!(wrong_key.status(), StatusCode::UNAUTHORIZED);
    }

    /// The whole of steps 1 and 2 against a mock GitHub: install callback,
    /// session cookie, template check, then a re-check with the session.
    #[tokio::test]
    async fn install_then_check_templates_end_to_end() {
        use serde_json::{Value, json};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let respond = |status: u16, body: Value| ResponseTemplate::new(status).set_body_json(body);
        let routes = [
            (
                "POST",
                "/login/oauth/access_token",
                200,
                json!({ "access_token": "user-token" }),
            ),
            (
                "GET",
                "/user/installations",
                200,
                json!({ "installations": [{
                "id": 42, "account": { "login": "octo", "type": "User" },
                "repository_selection": "selected",
                "html_url": "https://github.com/settings/installations/42"
            }] }),
            ),
            (
                "GET",
                "/user/installations/42/repositories",
                200,
                json!({ "repositories": [{
                "id": 7, "full_name": "octo/storefront", "private": true,
                "default_branch": "main", "html_url": "https://github.com/octo/storefront"
            }] }),
            ),
            (
                "POST",
                "/app/installations/42/access_tokens",
                201,
                json!({ "token": "installation-token" }),
            ),
            (
                "GET",
                "/repos/octo/storefront/contents/intent.policy.yml",
                200,
                json!({ "type": "file" }),
            ),
        ];
        for (verb, route, status, body) in routes {
            Mock::given(method(verb))
                .and(path(route))
                .respond_with(respond(status, body))
                .mount(&github)
                .await;
        }
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let client = GitHubClient::with_base_urls(base.clone(), base).unwrap();
        let app = app_with(Some(client));

        // Step 1 + 2: GitHub redirects back after the install.
        let response = get(
            app.clone(),
            "/github/setup?code=c&installation_id=42&setup_action=install&state=s",
            Some("intent_gh_state=s"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let cookies: Vec<String> = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(cookies.len(), 2, "clears the state and sets the session");
        let session = cookies
            .iter()
            .find(|c| c.starts_with("intent_session="))
            .and_then(|c| c.split(';').next())
            .unwrap()
            .to_owned();

        let body = json_body(response).await;
        assert_eq!(body["scope"]["status"], "single");
        assert_eq!(body["templates"]["status"], "checked");
        assert_eq!(body["templates"]["ready"], false);
        let missing: Vec<&str> = body["templates"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["present"] == false)
            .map(|f| f["path"].as_str().unwrap())
            .collect();
        assert_eq!(
            missing,
            [
                ".github/workflows/intent-ci.yml",
                ".github/workflows/intent-preview.yml"
            ]
        );

        // Re-check later with only the session cookie.
        let recheck = get(app, "/github/templates", Some(&session)).await;
        assert_eq!(recheck.status(), StatusCode::OK);
        let body = json_body(recheck).await;
        assert_eq!(body["repository"], "octo/storefront");
        assert_eq!(body["templates"]["status"], "checked");
    }

    async fn json_body(response: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}
