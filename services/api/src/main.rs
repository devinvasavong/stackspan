//! Stackspan HTTP API. One axum router, two ways to run it:
//! - On AWS Lambda (behind API Gateway) when `AWS_LAMBDA_RUNTIME_API` is set.
//! - As a plain local server on http://localhost:8787 otherwise (`PORT` to change).
//!
//! Policy versions go to DynamoDB when `APP_STATE_TABLE` is set (see store.rs).
//! Secret settings come from AWS Secrets Manager on Lambda (see settings.rs).

mod analysis;
mod audit;
mod collector;
mod demo;
mod dispatcher;
mod evidence;
mod limits;
mod onboarding;
mod planner;
mod pr_check;
mod queue;
mod release;
mod routes;
mod session;
mod settings;
mod store;
mod webhook;

use std::sync::Arc;

use axum::http::HeaderValue;
use session::SessionKey;
use stackspan_github::{GitHubAppConfig, GitHubClient};
use store::Store;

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
    /// Saved policy versions and preview targets.
    pub store: Store,
    /// The dashboard's origin, the only one allowed to call the API from a browser.
    pub web_origin: HeaderValue,
    /// Signs GitHub webhook deliveries (`GITHUB_WEBHOOK_SECRET`). `None` makes
    /// the webhook route answer 503, so unsigned events are never accepted.
    pub webhook_secret: Option<Vec<u8>>,
    /// Bedrock, when `BEDROCK_MODEL_ID` is set; plans come from the policy alone otherwise.
    pub planner: Option<planner::Planner>,
    /// Where work after a webhook's answer goes: SQS when deployed.
    pub queue: queue::Queue,
    /// The server's operational limits (FR-17).
    pub limits: limits::ServerLimits,
    /// The public demo's sandbox and scenarios (FR-16); `None` turns it off.
    pub demo: Option<demo::DemoConfig>,
    /// The S3 evidence bucket for approved manifests; `None` keeps them in DynamoDB only.
    pub evidence: Option<evidence::EvidenceStore>,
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
        // Local only: read services/api/.env (gitignored) wherever the API is
        // started from, e.g. the repository root through scripts/with-local-aws.sh.
        // Variables already set, such as the wrapper's AWS settings, win.
        let env_file = concat!(env!("CARGO_MANIFEST_DIR"), "/.env");
        if dotenvy::from_path(env_file).is_err() {
            eprintln!("no {env_file}: copy .env.example to configure GitHub");
        }
    }

    // Secret values from Secrets Manager on Lambda; the environment otherwise.
    let settings = settings::Settings::load().await?;
    if !settings.secret_names().is_empty() {
        println!(
            "from Secrets Manager: {}",
            settings.secret_names().join(", ")
        );
    }
    let github = match GitHubAppConfig::from_lookup(|name| settings.get(name)) {
        Ok(config) => Some(GitHub {
            config,
            client: GitHubClient::new()?,
        }),
        Err(error) => {
            eprintln!("GitHub routes disabled: {error}");
            None
        }
    };
    let session_key = SessionKey::from_value(settings.get("SESSION_SECRET"), on_lambda)?;
    let web_origin = settings
        .get("WEB_ORIGIN")
        .unwrap_or_else(|| "http://localhost:3000".into());
    let web_origin =
        HeaderValue::from_str(&web_origin).map_err(|_| "WEB_ORIGIN is not a valid origin")?;
    let store = Store::from_env(on_lambda).await?;
    let state = AppState(Arc::new(Inner {
        github,
        secure_cookies: on_lambda,
        session_key,
        store,
        web_origin,
        webhook_secret: settings
            .get("GITHUB_WEBHOOK_SECRET")
            .filter(|secret| !secret.is_empty())
            .map(String::into_bytes),
        planner: planner::Planner::from_env().await,
        queue: queue::Queue::from_env(on_lambda).await,
        limits: limits::ServerLimits::from_env(),
        demo: demo::DemoConfig::from_env(),
        evidence: evidence::EvidenceStore::from_env(on_lambda).await,
    }));

    // The same binary is the queue's worker (see queue.rs): Terraform deploys
    // it twice, once with STACKSPAN_ROLE=worker behind the SQS event source.
    if on_lambda && std::env::var("STACKSPAN_ROLE").as_deref() == Ok("worker") {
        use lambda_http::{LambdaEvent, lambda_runtime, service_fn};
        let handler = service_fn(
            move |event: LambdaEvent<aws_lambda_events::event::sqs::SqsEvent>| {
                let state = state.clone();
                async move { Ok::<_, lambda_http::Error>(queue::handle(&state, event.payload).await) }
            },
        );
        return lambda_runtime::run(handler).await;
    }

    let app = routes::router(state);
    if on_lambda {
        lambda_http::run(app).await
    } else {
        let port = std::env::var("PORT").unwrap_or_else(|_| "8787".into());
        let address = format!("127.0.0.1:{port}");
        let listener = tokio::net::TcpListener::bind(&address).await?;
        println!("stackspan-api listening on http://{address}");
        axum::serve(listener, app).await?;
        Ok(())
    }
}
