//! Intent HTTP API. One axum router, two ways to run it:
//! - On AWS Lambda (behind API Gateway) when `AWS_LAMBDA_RUNTIME_API` is set.
//! - As a plain local server on http://localhost:8787 otherwise.

mod onboarding;
mod routes;
mod session;

use std::sync::Arc;

use intent_github::{GitHubAppConfig, GitHubClient};
use session::SessionKey;

/// Shared by every request. Cloning an `AppState` only bumps a reference count.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    /// `None` until the GitHub App is configured; the GitHub routes then answer 503
    /// and `/health` keeps working.
    pub github: Option<GitHub>,
    /// Cookies get the `Secure` flag everywhere except the local http server.
    pub secure_cookies: bool,
    /// Signs the onboarding session cookie.
    pub session_key: SessionKey,
}

pub struct GitHub {
    pub config: GitHubAppConfig,
    pub client: GitHubClient,
}

impl std::ops::Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

#[tokio::main]
async fn main() -> Result<(), lambda_http::Error> {
    let on_lambda = std::env::var_os("AWS_LAMBDA_RUNTIME_API").is_some();
    if !on_lambda {
        // Local only: read services/api/.env if it exists. It is gitignored.
        dotenvy::dotenv().ok();
    }

    let github = match GitHubAppConfig::from_env() {
        Ok(config) => Some(GitHub {
            config,
            client: GitHubClient::new()?,
        }),
        Err(error) => {
            eprintln!("GitHub routes disabled: {error}");
            None
        }
    };
    let session_key = SessionKey::from_env(on_lambda)?;
    let state = AppState(Arc::new(Inner {
        github,
        secure_cookies: on_lambda,
        session_key,
    }));
    let app = routes::router(state);

    if on_lambda {
        lambda_http::run(app).await
    } else {
        let address = "127.0.0.1:8787";
        let listener = tokio::net::TcpListener::bind(address).await?;
        println!("intent-api listening on http://{address}");
        axum::serve(listener, app).await?;
        Ok(())
    }
}
