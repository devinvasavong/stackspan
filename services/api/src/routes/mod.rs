mod demo;
mod emulator;
mod github;
mod policies;
mod preview;
mod runs;
pub mod webhooks;

use axum::http::StatusCode;
use axum::http::{Method, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::{AllowOrigin, CorsLayer};

use axum::extract::State;

use crate::AppState;

pub fn router(state: AppState) -> Router {
    // The dashboard runs on another origin and calls these routes with the
    // session cookie, so only its origin may read responses or send JSON.
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([state.web_origin.clone()]))
        .allow_credentials(true)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE]);

    Router::new()
        .route("/health", get(health))
        .route("/tools", get(tools))
        .route("/integrations", get(integrations))
        .route("/demo", get(demo::scenarios))
        .route("/demo/runs", post(demo::launch_run))
        .route("/demo/runs/{run_id}", get(demo::show_run))
        .route("/emulator", get(emulator::snapshot))
        .route("/emulator/tables/{table_name}/items", get(emulator::items))
        .route("/github/install", get(github::start_install))
        .route("/github/connect", get(github::start_connect))
        .route("/github/setup", get(github::setup_callback))
        .route("/github/templates", get(github::recheck_templates))
        .route(
            "/github/repositories",
            get(github::repositories).post(github::choose_repository),
        )
        .route("/session", get(policies::session))
        .route("/webhooks/github", post(webhooks::receive))
        // Also under /api, a common prefix for the URL in the App's settings.
        .route("/api/webhooks/github", post(webhooks::receive))
        .route("/repositories/{id}/events", get(webhooks::last_event))
        .route("/repositories/{id}/runs", get(runs::list))
        .route("/repositories/{id}/usage", get(runs::usage))
        .route("/repositories/{id}/runs/{run_id}", get(runs::show))
        .route(
            "/repositories/{id}/runs/{run_id}/analyze",
            post(runs::analyze),
        )
        .route("/repositories/{id}/runs/{run_id}/plan", post(runs::plan))
        .route(
            "/repositories/{id}/runs/{run_id}/dispatch",
            post(runs::dispatch),
        )
        .route(
            "/repositories/{id}/runs/{run_id}/collect",
            post(runs::collect),
        )
        .route(
            "/repositories/{id}/runs/{run_id}/decision",
            post(runs::decide),
        )
        .route(
            "/repositories/{id}/runs/{run_id}/manifest",
            get(runs::manifest),
        )
        .route("/repositories/{id}/runs/{run_id}/retry", post(runs::retry))
        .route(
            "/repositories/{id}/policies",
            get(policies::list).post(policies::create),
        )
        .route(
            "/repositories/{id}/policies/validate",
            post(policies::validate),
        )
        .route(
            "/repositories/{id}/preview-target",
            get(preview::show).post(preview::save),
        )
        .route(
            "/repositories/{id}/preview-target/variables",
            get(preview::variables),
        )
        .fallback(not_found)
        .layer(cors)
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "service": "stackspan-api" }))
}

/// `GET /tools`: the fixed execution catalog (PRD §10), the only actions a
/// plan can contain, with the workflow each dispatches.
async fn tools() -> Json<serde_json::Value> {
    use stackspan_core::dispatch::workflow_for;
    use stackspan_core::plan::TOOLS;
    let tools: Vec<_> = TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "after": t.after,
                "needs": t.needs,
                "minutes": t.minutes,
                "workflow": workflow_for(t.name),
            })
        })
        .collect();
    Json(json!({ "tools": tools }))
}

/// `GET /integrations`: what this server is actually set up with. Nothing
/// secret: whether each service is configured, and how.
async fn integrations(State(state): State<AppState>) -> Json<serde_json::Value> {
    let store = match &state.store {
        crate::store::Store::Memory(_) => "memory",
        crate::store::Store::DynamoDb(_) => "dynamodb",
    };
    let queue = match &state.queue {
        crate::queue::Queue::InProcess => "in_process",
        crate::queue::Queue::Sqs { .. } => "sqs",
    };
    Json(json!({
        "github": {
            "configured": state.github.is_some(),
            "app_slug": state.github.as_ref().map(|g| g.config.app_slug.clone()),
            "webhooks": state.webhook_secret.is_some(),
        },
        "model": state.planner.as_ref().map(|p| p.model_id.clone()),
        "store": store,
        "queue": queue,
        "demo": state.demo.as_ref().map(|d| d.repository.clone()),
    }))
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
    use axum::http::{HeaderValue, Request, StatusCode, header};
    use tower::ServiceExt;

    use super::router;
    use crate::session::{OnboardingSession, SessionKey};
    use crate::{AppState, GitHub, Inner};
    use stackspan_github::{AppPrivateKey, GitHubAppConfig, GitHubClient, Secret};

    fn session_key() -> SessionKey {
        SessionKey::new(&[7u8; 32]).unwrap()
    }

    fn app(configured: bool) -> axum::Router {
        app_with(configured.then(|| GitHubClient::new().unwrap()))
    }

    /// `client` decides which GitHub the app talks to: the real one or a mock.
    fn app_with(client: Option<GitHubClient>) -> axum::Router {
        router(state_with(client))
    }

    fn state_with(client: Option<GitHubClient>) -> AppState {
        state_with_limits(client, Default::default())
    }

    fn state_with_limits(
        client: Option<GitHubClient>,
        limits: crate::limits::ServerLimits,
    ) -> AppState {
        state_with_demo(client, limits, None)
    }

    fn state_with_demo(
        client: Option<GitHubClient>,
        limits: crate::limits::ServerLimits,
        demo: Option<crate::demo::DemoConfig>,
    ) -> AppState {
        let github = client.map(|client| GitHub {
            config: GitHubAppConfig {
                app_slug: "stackspan-dev".into(),
                client_id: "Iv1.test".into(),
                client_secret: Secret::new("test-secret"),
                private_key: AppPrivateKey::from_pem(include_bytes!(
                    "../../../../crates/stackspan-github/tests/fixtures/test-app-key.pem"
                ))
                .unwrap(),
            },
            client,
        });
        AppState(Arc::new(Inner {
            github,
            secure_cookies: true,
            session_key: session_key(),
            store: Default::default(),
            web_origin: HeaderValue::from_static("http://localhost:3000"),
            webhook_secret: Some(WEBHOOK_SECRET.to_vec()),
            planner: None,
            queue: crate::queue::Queue::InProcess,
            limits,
            demo,
            evidence: None,
        }))
    }

    /// A run left `Dispatching` by a dispatch that died after GitHub started
    /// `build` but before the run was saved, with a claim `age` seconds old.
    async fn stuck_run(state: &AppState, age: u64) -> String {
        use serde_json::json;

        let received = state
            .store
            .record_pull_request(crate::webhook::PullRequestEvent {
                repository_id: 7,
                repository: "octo/app".into(),
                number: 5,
                action: "opened".into(),
                title: "Orders".into(),
                head_sha: "a".repeat(40),
                head_ref: "feature/orders".into(),
                sender: "octo".into(),
                installation_id: 42,
                default_branch: "main".into(),
                before_sha: None,
                rerun: false,
            })
            .await
            .unwrap();
        let plan: stackspan_core::plan::CompiledPlan = serde_json::from_value(json!({
            "revision": 1, "policy_version": null, "summary": "s", "planner": "policy",
            "corrections": [], "estimated_minutes": 10, "within_limits": true,
            "nodes": [
                { "id": "build", "depends_on": [], "origin": { "kind": "required" }, "reason": "r" },
                { "id": "dependency_scan", "depends_on": [], "origin": { "kind": "required" }, "reason": "r" },
                { "id": "unit_tests", "depends_on": ["build"], "origin": { "kind": "required" }, "reason": "r" }
            ]
        }))
        .unwrap();
        let at = crate::dispatcher::now() - age;
        state
            .store
            .transition(
                7,
                &received.run_id,
                &[crate::store::RunState::Queued],
                &|run| {
                    run.plan = Some(plan.clone());
                    run.status = crate::store::RunState::Dispatching;
                    run.dispatch_claim = Some(crate::store::DispatchClaim {
                        id: "dead".into(),
                        at,
                        recovers: false,
                    });
                },
            )
            .await
            .unwrap();
        received.run_id
    }

    #[tokio::test]
    async fn a_dispatch_that_died_is_taken_over_without_starting_checks_twice() {
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let state = state_with(Some(
            GitHubClient::with_base_urls(
                url::Url::parse(&format!("{}/", github.uri())).unwrap(),
                url::Url::parse(&format!("{}/", github.uri())).unwrap(),
            )
            .unwrap(),
        ));
        let run_id = stuck_run(&state, crate::dispatcher::CLAIM_LEASE_SECONDS + 60).await;

        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
            .mount(&github)
            .await;
        // GitHub already runs build #1 for this run; another run's build doesn't count.
        Mock::given(method("GET"))
            .and(path(
                "/repos/octo/app/actions/workflows/stackspan-ci.yml/runs",
            ))
            .and(query_param("event", "workflow_dispatch"))
            .and(query_param("branch", "main"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "workflow_runs": [
                { "id": 900, "html_url": "https://github.com/octo/app/actions/runs/900",
                  "display_title": "Stackspan build · 1797000000000-bbbbbbb/build #1" },
                { "id": 901, "html_url": "https://github.com/octo/app/actions/runs/901",
                  "display_title": format!("Stackspan build · {run_id}/build #1") }
            ] })),
            )
            .expect(1)
            .mount(&github)
            .await;
        for (tool, expected, id) in [("build", 0, 0), ("dependency_scan", 1, 902)] {
            Mock::given(method("POST"))
                .and(path(
                    "/repos/octo/app/actions/workflows/stackspan-ci.yml/dispatches",
                ))
                .and(body_partial_json(json!({ "inputs": { "tool": tool } })))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "workflow_run_id": id,
                    "html_url": format!("https://github.com/octo/app/actions/runs/{id}")
                })))
                .expect(expected)
                .mount(&github)
                .await;
        }

        let run = crate::dispatcher::dispatch_ready(&state, 7, &run_id, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, crate::store::RunState::Executing);
        assert_eq!(run.dispatch_claim, None);
        let started: Vec<_> = run
            .jobs
            .iter()
            .map(|j| (j.node_id.as_str(), j.workflow_run_id))
            .collect();
        assert_eq!(
            started,
            [("build", Some(901)), ("dependency_scan", Some(902))]
        );
    }

    /// A run whose checks all finished: `nodes` planned, each succeeded.
    async fn finished_run(state: &AppState, number: u64, nodes: &[&str]) -> String {
        use serde_json::json;

        let sha = "a".repeat(40);
        let received = state
            .store
            .record_pull_request(crate::webhook::PullRequestEvent {
                repository_id: 7,
                repository: "octo/app".into(),
                number,
                action: "opened".into(),
                title: "Orders".into(),
                head_sha: sha.clone(),
                head_ref: format!("feature/{number}"),
                sender: "octo".into(),
                installation_id: 42,
                default_branch: "main".into(),
                before_sha: None,
                rerun: false,
            })
            .await
            .unwrap();
        let plan: stackspan_core::plan::CompiledPlan = serde_json::from_value(json!({
            "revision": 1, "policy_version": null, "summary": "s", "planner": "policy",
            "corrections": [], "estimated_minutes": 10, "within_limits": true,
            "nodes": nodes.iter().map(|id| json!({ "id": id, "depends_on": [], "origin": { "kind": "required" }, "reason": "r" })).collect::<Vec<_>>()
        }))
        .unwrap();
        let jobs: Vec<stackspan_core::dispatch::Job> = nodes
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let artifacts = if *id == "build" {
                    json!([{ "id": 1, "name": format!("build-{sha}"), "digest": "sha256:abc", "size_in_bytes": 10, "expired": false }])
                } else {
                    json!([])
                };
                serde_json::from_value(json!({
                    "node_id": id, "attempt": 1, "workflow": "stackspan-ci.yml", "status": "succeeded",
                    "workflow_run_id": 900 + i, "html_url": "https://github.com/octo/app/actions/runs/900",
                    "dispatched_at": crate::dispatcher::now(), "error": null,
                    "evidence": { "conclusion": "success", "workflow_sha": "f".repeat(40), "run_attempt": 1,
                                  "artifacts": artifacts, "collected_at": 2 }
                }))
                .unwrap()
            })
            .collect();
        state
            .store
            .transition(
                7,
                &received.run_id,
                &[crate::store::RunState::Queued],
                &|run| {
                    run.analysis = Some(stackspan_core::change_analysis::analyze(&[], 0));
                    run.plan = Some(plan.clone());
                    run.jobs = jobs.clone();
                    run.status = crate::store::RunState::Executing;
                },
            )
            .await
            .unwrap();
        // Nothing is running, so collecting settles it through the gate.
        crate::collector::collect(state, 7, &received.run_id, None)
            .await
            .unwrap();
        received.run_id
    }

    #[tokio::test]
    async fn only_a_maintainer_approves_and_only_what_the_gate_passed() {
        use serde_json::json;
        use sha2::Digest;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let state = state_with(Some(
            GitHubClient::with_base_urls(base.clone(), base).unwrap(),
        ));
        let app = router(state.clone());
        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
            .mount(&github)
            .await;
        for (login, role) in [("octo", "admin"), ("writer", "write")] {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/repos/octo/app/collaborators/{login}/permission"
                )))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({ "permission": role, "role_name": role })),
                )
                .mount(&github)
                .await;
        }
        for number in [5, 6] {
            Mock::given(method("GET"))
                .and(path(format!("/repos/octo/app/pulls/{number}")))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(
                        json!({ "state": "open", "head": { "sha": "a".repeat(40) } }),
                    ),
                )
                .mount(&github)
                .await;
        }
        let cookie = |login: &str| {
            format!(
                "stackspan_session={}",
                session_key().encode(&OnboardingSession::new(
                    42,
                    7,
                    "octo/app".into(),
                    "main".into(),
                    login.into()
                ))
            )
        };
        let (maintainer, writer) = (cookie("octo"), cookie("writer"));

        let ready = finished_run(
            &state,
            5,
            &[
                "build",
                "unit_tests",
                "dependency_scan",
                "deploy_preview",
                "preview_health",
            ],
        )
        .await;
        let uri = format!("/repositories/7/runs/{ready}");
        let run = json_body(get(app.clone(), &uri, Some(&maintainer)).await).await["run"].clone();
        assert_eq!(run["status"], "awaiting_approval", "{run}");
        assert_eq!(run["gate"]["ready"], true);

        let decide = |cookie: String, body: serde_json::Value| {
            let (app, uri) = (app.clone(), format!("{uri}/decision"));
            async move { post(&app, &uri, &cookie, body).await }
        };
        let approve = json!({ "approve": true, "head_sha": "a".repeat(40), "plan_revision": 1, "note": "Looks good" });

        // No manifest before a decision.
        let early = get(app.clone(), &format!("{uri}/manifest"), Some(&maintainer)).await;
        assert_eq!(early.status(), StatusCode::NOT_FOUND);
        // Write access isn't enough.
        let refused = decide(writer.clone(), approve.clone()).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert!(
            json_body(refused).await["message"]
                .as_str()
                .unwrap()
                .contains("the write role")
        );
        // An approval is for what the person saw.
        let stale = decide(
            maintainer.clone(),
            json!({ "approve": true, "head_sha": "a".repeat(40), "plan_revision": 2 }),
        )
        .await;
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(stale).await["error"], "run_changed");

        let approved = decide(maintainer.clone(), approve.clone()).await;
        assert_eq!(approved.status(), StatusCode::OK);
        let run = json_body(approved).await["run"].clone();
        assert_eq!(run["status"], "release_ready");
        let decision = &run["decision"];
        assert_eq!(
            (decision["by"].as_str(), decision["approved"].as_bool()),
            (Some("octo"), Some(true))
        );
        assert_eq!(decision["binding"]["build_digest"], "sha256:abc");
        assert_eq!(decision["binding"]["preview_workflow_run_id"], 904);
        assert_eq!(decision["manifest"]["note"], "Looks good");
        // The history says who asked for what, and what was refused (FR-15).
        let history: Vec<(String, String)> = run["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["kind"].as_str().unwrap().to_owned(),
                    e["actor"].as_str().unwrap_or("").to_owned(),
                )
            })
            .collect();
        let seen = |kind: &str, actor: &str| history.contains(&(kind.to_owned(), actor.to_owned()));
        assert_eq!(history[0], ("started".to_owned(), "octo".to_owned()));
        assert!(
            seen("analyzed", "") && seen("planned", "") && seen("gate_evaluated", ""),
            "{history:?}"
        );
        assert!(
            seen("refused", "writer") && seen("refused", "octo"),
            "{history:?}"
        );
        assert_eq!(
            history.last().unwrap(),
            &("decided".to_owned(), "octo".to_owned())
        );
        let refusal = run["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["actor"] == "writer")
            .unwrap();
        assert_eq!(refusal["action"], "approve");
        assert!(
            refusal["reason"]
                .as_str()
                .unwrap()
                .contains("the write role")
        );

        // The manifest is served byte for byte as its digest says.
        let manifest = get(app.clone(), &format!("{uri}/manifest"), Some(&maintainer)).await;
        assert_eq!(manifest.status(), StatusCode::OK);
        let header = manifest.headers()["x-stackspan-manifest-digest"]
            .to_str()
            .unwrap()
            .to_owned();
        let bytes = axum::body::to_bytes(manifest.into_body(), 1 << 20)
            .await
            .unwrap();
        let digest = format!("sha256:{:x}", sha2::Sha256::digest(&bytes));
        assert_eq!(
            (header.as_str(), &decision["manifest_digest"]),
            (digest.as_str(), &json!(digest))
        );

        // Decided once.
        let again = decide(maintainer.clone(), approve.clone()).await;
        assert_eq!(again.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(again).await["error"], "not_awaiting_decision");

        // The plan left out dependency_scan, which the policy requires: every
        // planned check passed, and the gate still blocks.
        let short = finished_run(
            &state,
            6,
            &["build", "unit_tests", "deploy_preview", "preview_health"],
        )
        .await;
        let uri = format!("/repositories/7/runs/{short}");
        let run = json_body(get(app.clone(), &uri, Some(&maintainer)).await).await["run"].clone();
        assert_eq!(run["status"], "blocked");
        assert_eq!(
            run["gate"]["checks"][2]["blocker"],
            "no result: it never ran"
        );
        let blocked = post(
            &app,
            &format!("{uri}/decision"),
            &maintainer,
            approve.clone(),
        )
        .await;
        assert_eq!(blocked.status(), StatusCode::CONFLICT);
        let rejected = post(
            &app,
            &format!("{uri}/decision"),
            &maintainer,
            json!({ "approve": false, "head_sha": "a".repeat(40), "plan_revision": 1 }),
        )
        .await;
        assert_eq!(rejected.status(), StatusCode::OK);
        let run = json_body(rejected).await["run"].clone();
        assert_eq!(run["status"], "rejected");
        assert_eq!(run["decision"]["manifest"], serde_json::Value::Null);
    }

    /// A run with one check, `unit_tests`, running as workflow run 950.
    async fn running_run(state: &AppState, number: u64) -> String {
        use serde_json::json;

        let received = state
            .store
            .record_pull_request(crate::webhook::PullRequestEvent {
                repository_id: 7,
                repository: "octo/app".into(),
                number,
                action: "opened".into(),
                title: "Orders".into(),
                head_sha: format!("{number:a<40x}"),
                head_ref: format!("feature/{number}"),
                sender: "octo".into(),
                installation_id: 42,
                default_branch: "main".into(),
                before_sha: None,
                rerun: false,
            })
            .await
            .unwrap();
        let plan: stackspan_core::plan::CompiledPlan = serde_json::from_value(json!({
            "revision": 1, "policy_version": null, "summary": "s", "planner": "policy",
            "corrections": [], "estimated_minutes": 10, "within_limits": true,
            "nodes": [{ "id": "unit_tests", "depends_on": [], "origin": { "kind": "required" }, "reason": "r" }]
        }))
        .unwrap();
        let job: stackspan_core::dispatch::Job = serde_json::from_value(json!({
            "node_id": "unit_tests", "attempt": 1, "workflow": "stackspan-ci.yml", "status": "dispatched",
            "workflow_run_id": 950, "html_url": null, "dispatched_at": crate::dispatcher::now(), "error": null, "evidence": null
        }))
        .unwrap();
        state
            .store
            .transition(
                7,
                &received.run_id,
                &[crate::store::RunState::Queued],
                &|run| {
                    run.analysis = Some(stackspan_core::change_analysis::analyze(&[], 0));
                    run.plan = Some(plan.clone());
                    run.jobs = vec![job.clone()];
                    run.status = crate::store::RunState::Executing;
                },
            )
            .await
            .unwrap();
        received.run_id
    }

    /// The health check gets the Amplify job the deployment reported. A report
    /// GitHub couldn't serve is read again before anything else starts.
    #[tokio::test]
    async fn the_health_check_receives_the_deployment_it_checks() {
        use serde_json::json;
        use std::io::Write;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let state = state_with(Some(
            GitHubClient::with_base_urls(base.clone(), base).unwrap(),
        ));
        let target = stackspan_core::preview_target::PreviewTargetInput {
            amplify_app_id: "d1a2b3c4d5e6f7".into(),
            role_arn: "arn:aws:iam::123456789012:role/stackspan-preview".into(),
            ..stackspan_core::preview_target::PreviewTargetInput::starter("us-east-1")
        }
        .validate("main")
        .target
        .unwrap();
        state
            .store
            .save_preview_target(7, &target, "octo".into())
            .await
            .unwrap();

        let run_id = running_run(&state, 8).await;
        let plan: stackspan_core::plan::CompiledPlan = serde_json::from_value(json!({
            "revision": 1, "policy_version": null, "summary": "s", "planner": "policy",
            "corrections": [], "estimated_minutes": 10, "within_limits": true,
            "nodes": [
                { "id": "deploy_preview", "depends_on": [], "origin": { "kind": "required" }, "reason": "r" },
                { "id": "preview_health", "depends_on": ["deploy_preview"], "origin": { "kind": "required" }, "reason": "r" }
            ]
        }))
        .unwrap();
        state
            .store
            .transition(7, &run_id, &[crate::store::RunState::Executing], &|run| {
                run.plan = Some(plan.clone());
                run.jobs[0].node_id = "deploy_preview".into();
                run.jobs[0].workflow = "stackspan-preview.yml".into();
            })
            .await
            .unwrap();

        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/runs/950"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": 950, "event": "workflow_dispatch", "path": ".github/workflows/stackspan-preview.yml",
                "head_branch": "main", "head_sha": "f".repeat(40), "status": "completed",
                "conclusion": "success", "run_attempt": 1,
                "html_url": "https://github.com/octo/app/actions/runs/950",
                "repository": { "id": 7 }
            })))
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/runs/950/artifacts"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "artifacts": [
                { "id": 77, "name": "stackspan-evidence-deploy_preview-1", "digest": "sha256:ab",
                  "size_in_bytes": 300, "expired": false }
            ] })),
            )
            .mount(&github)
            .await;
        let mut report = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut report);
        zip.start_file(
            "stackspan-evidence.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(br#"{"schema":1,"status":"success","deployment_id":"7"}"#)
            .unwrap();
        zip.finish().unwrap();
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/artifacts/77/zip"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/artifacts/77/zip"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(report.into_inner()))
            .mount(&github)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/repos/octo/app/actions/workflows/stackspan-preview.yml/dispatches",
            ))
            .and(body_partial_json(json!({ "inputs": {
                "tool": "preview_health", "deployment_id": "7"
            } })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "workflow_run_id": 951, "html_url": "https://github.com/octo/app/actions/runs/951"
            })))
            .expect(1)
            .mount(&github)
            .await;

        let run = crate::collector::collect(&state, 7, &run_id, None)
            .await
            .unwrap()
            .unwrap();
        assert!(run.collect_error.is_some());
        assert_eq!(run.jobs.len(), 1);
        assert_eq!(
            run.jobs[0].status,
            stackspan_core::dispatch::JobStatus::Dispatched
        );

        let run = crate::collector::collect(&state, 7, &run_id, None)
            .await
            .unwrap()
            .unwrap();
        let health = run
            .jobs
            .iter()
            .find(|j| j.node_id == "preview_health")
            .unwrap();
        assert_eq!(health.workflow_run_id, Some(951), "{:?}", health.error);
    }

    /// The calls made to GitHub's Checks API so far: method, path, body.
    async fn check_calls(
        github: &wiremock::MockServer,
    ) -> Vec<(String, String, serde_json::Value)> {
        github
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.url.path().contains("/check-runs"))
            .map(|r| {
                let body = serde_json::from_slice(&r.body).unwrap();
                (r.method.to_string(), r.url.path().to_owned(), body)
            })
            .collect()
    }

    #[tokio::test]
    async fn the_pull_request_check_follows_the_run() {
        use crate::store::RunState;
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path, path_regex};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let state = state_with(Some(
            GitHubClient::with_base_urls(base.clone(), base).unwrap(),
        ));
        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .and(body_partial_json(
                json!({ "permissions": { "checks": "write" } }),
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
            .mount(&github)
            .await;
        for id in [71, 72, 73] {
            Mock::given(method("POST"))
                .and(path("/repos/octo/app/check-runs"))
                .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "id": id })))
                .up_to_n_times(1)
                .mount(&github)
                .await;
        }
        Mock::given(method("PATCH"))
            .and(path_regex("^/repos/octo/app/check-runs/7[123]$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": 71 })))
            .mount(&github)
            .await;
        let set = async |id: &str, status: RunState| {
            state
                .store
                .transition(
                    7,
                    id,
                    &[
                        RunState::AwaitingApproval,
                        RunState::Queued,
                        RunState::ChecksFailed,
                    ],
                    &|run| run.status = status,
                )
                .await
                .unwrap();
            crate::pr_check::publish(&state, 7, id).await.unwrap();
        };
        let nodes = [
            "build",
            "dependency_scan",
            "unit_tests",
            "deploy_preview",
            "preview_health",
        ];

        // Waiting for approval: pending, so a required check blocks the merge.
        let first = finished_run(&state, 5, &nodes).await;
        crate::pr_check::publish(&state, 7, &first).await.unwrap();
        crate::pr_check::publish(&state, 7, &first).await.unwrap();
        let calls = check_calls(&github).await;
        assert_eq!(calls.len(), 1, "the same state is posted once: {calls:?}");
        let (verb, _, body) = &calls[0];
        assert_eq!(verb, "POST");
        assert_eq!(body["name"], "Stackspan release gate");
        assert_eq!(body["head_sha"], "a".repeat(40));
        assert_eq!(body["status"], "in_progress");
        assert!(body.get("conclusion").is_none());
        assert_eq!(
            body["output"]["title"],
            "Waiting for a maintainer's approval"
        );
        assert_eq!(
            body["details_url"],
            format!("http://localhost:3000/dashboard/runs/{first}")
        );

        // Approved: the same check passes.
        set(&first, RunState::ReleaseReady).await;
        let (verb, at, body) = check_calls(&github).await.pop().unwrap();
        assert_eq!(
            (verb.as_str(), at.as_str()),
            ("PATCH", "/repos/octo/app/check-runs/71")
        );
        assert_eq!(body["conclusion"], "success");

        // The same commit runs again: the approval stops counting before the
        // new check appears, and the old run can't post any more.
        let again = state
            .store
            .record_pull_request(crate::webhook::PullRequestEvent {
                repository_id: 7,
                repository: "octo/app".into(),
                number: 5,
                action: "demo".into(),
                title: "Orders".into(),
                head_sha: "a".repeat(40),
                head_ref: "feature/5".into(),
                sender: "octo".into(),
                installation_id: 42,
                default_branch: "main".into(),
                before_sha: None,
                rerun: true,
            })
            .await
            .unwrap()
            .run_id;
        crate::pr_check::publish(&state, 7, &again).await.unwrap();
        crate::pr_check::publish(&state, 7, &first).await.unwrap();
        let calls = check_calls(&github).await;
        assert_eq!(calls.len(), 4, "{calls:?}");
        assert_eq!(calls[2].1, "/repos/octo/app/check-runs/71");
        assert_eq!(calls[2].2["conclusion"], "cancelled");
        assert_eq!(calls[3].0, "POST");
        assert_eq!(calls[3].2["status"], "queued");

        // A retry after a failure starts a new check; the failed one stays.
        set(&again, RunState::ChecksFailed).await;
        set(&again, RunState::Executing).await;
        let calls = check_calls(&github).await;
        assert_eq!(calls.len(), 6, "{calls:?}");
        assert_eq!(calls[4].1, "/repos/octo/app/check-runs/72");
        assert_eq!(calls[4].2["conclusion"], "failure");
        assert_eq!(calls[5].0, "POST");
        assert_eq!(calls[5].2["status"], "in_progress");
    }

    #[tokio::test]
    async fn without_the_checks_permission_runs_go_on() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let state = state_with(Some(
            GitHubClient::with_base_urls(base.clone(), base).unwrap(),
        ));
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(422))
            .expect(1)
            .mount(&github)
            .await;
        let nodes = [
            "build",
            "dependency_scan",
            "unit_tests",
            "deploy_preview",
            "preview_health",
        ];
        let id = finished_run(&state, 5, &nodes).await;
        // The run asked for its check by itself.
        for _ in 0..100 {
            if !github.received_requests().await.unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(github.received_requests().await.unwrap().len(), 1);
        // Refused once; the same state isn't tried again.
        crate::pr_check::publish(&state, 7, &id).await.unwrap();
        crate::pr_check::publish(&state, 7, &id).await.unwrap();
        let run = state.store.run(7, &id).await.unwrap().unwrap();
        assert_eq!(run.status, crate::store::RunState::AwaitingApproval);
    }

    /// A run planned with one check, `unit_tests`, that hasn't started.
    async fn planned_run(state: &AppState, number: u64) -> String {
        let received = state
            .store
            .record_pull_request(crate::webhook::PullRequestEvent {
                repository_id: 7,
                repository: "octo/app".into(),
                number,
                action: "opened".into(),
                title: "Orders".into(),
                // Distinct commits, so runs made in the same millisecond
                // still get distinct ids.
                head_sha: format!("{number:0<40x}"),
                head_ref: format!("feature/{number}"),
                sender: "octo".into(),
                installation_id: 42,
                default_branch: "main".into(),
                before_sha: None,
                rerun: false,
            })
            .await
            .unwrap();
        let plan: stackspan_core::plan::CompiledPlan = serde_json::from_value(serde_json::json!({
            "revision": 1, "policy_version": null, "summary": "s", "planner": "policy",
            "corrections": [], "estimated_minutes": 10, "within_limits": true,
            "nodes": [{ "id": "unit_tests", "depends_on": [], "origin": { "kind": "required" }, "reason": "r" }]
        }))
        .unwrap();
        state
            .store
            .transition(
                7,
                &received.run_id,
                &[crate::store::RunState::Queued],
                &|run| {
                    run.analysis = Some(stackspan_core::change_analysis::analyze(&[], 0));
                    run.plan = Some(plan.clone());
                    run.status = crate::store::RunState::Planned;
                },
            )
            .await
            .unwrap();
        received.run_id
    }

    #[tokio::test]
    async fn visitors_launch_demo_scenarios_within_the_caps_and_see_them_sanitized() {
        use crate::store::RunState;
        use serde_json::{Value, json};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let state = state_with_demo(
            Some(GitHubClient::with_base_urls(base.clone(), base).unwrap()),
            crate::limits::ServerLimits {
                max_active_runs: 1,
                ..Default::default()
            },
            Some(crate::demo::DemoConfig {
                repository: "octo/app".into(),
                repository_id: 7,
                // Found from GitHub at each launch.
                installation_id: 0,
                scenarios: vec![("a".into(), 5)],
                launches_per_day: 2,
            }),
        );
        let app = router(state.clone());
        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/installation"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": 42 })))
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls/5"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "state": "open", "title": "Demo A", "changed_files": 1,
                "head": { "sha": "c".repeat(40), "ref": "demo/a-presentation" },
                "base": { "ref": "main" }
            })))
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls/5/files"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "filename": "app/page.tsx", "status": "modified", "additions": 4, "deletions": 2 }
            ])))
            .mount(&github)
            .await;
        // Another run holds the repository's one slot, so a launched run
        // stays in progress: planned, waiting.
        running_run(&state, 9).await;

        let send = |request: Request<Body>| {
            let app = app.clone();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, serde_json::from_slice::<Value>(&body).unwrap())
            }
        };
        let launch = || {
            Request::post("/demo/runs")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"scenario":"a"}"#))
                .unwrap()
        };

        let (status, body) = send(launch()).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let first = body["run"]["id"].as_str().unwrap().to_string();
        assert_eq!(body["run"]["sender"], "demo visitor");
        assert_eq!(body["run"]["installation_id"], 0);
        assert_eq!(body["run"]["head_ref"], "demo/a-presentation");
        assert_eq!(body["run"]["analysis"]["total_files"], 1);

        // One at a time per scenario.
        let (status, body) = send(launch()).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["run_id"], first.as_str());

        // Once it's over, the same commit runs again as a new run.
        state
            .store
            .transition(
                7,
                &first,
                &[RunState::Planned, RunState::Analyzed],
                &|run| {
                    run.status = RunState::ChecksFailed;
                },
            )
            .await
            .unwrap();
        let (status, body) = send(launch()).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let second = body["run"]["id"].as_str().unwrap().to_string();
        assert_ne!(second, first);
        assert_eq!(body["run"]["head_sha"], "c".repeat(40));

        // Two launches a day, here.
        state
            .store
            .transition(
                7,
                &second,
                &[RunState::Planned, RunState::Analyzed],
                &|run| {
                    run.status = RunState::ChecksFailed;
                },
            )
            .await
            .unwrap();
        let (status, body) = send(launch()).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(body["error"], "demo_budget");

        let (status, body) = send(Request::get("/demo").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["launches_today"], 2);
        assert_eq!(body["scenarios"][0]["latest_run"]["id"], second.as_str());
        assert_eq!(body["scenarios"][0]["running"], false);

        let (status, body) = send(
            Request::get(format!("/demo/runs/{first}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["run"]["status"], "superseded");
        assert!(
            body["run"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e["actor"].is_null() || e["actor"] == "demo visitor"),
            "no GitHub logins: {}",
            body["run"]["events"]
        );
        let (status, _) = send(Request::get("/demo/runs/nope").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = send(
            Request::post("/demo/runs")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"scenario":"z"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn operational_limits_hold_runs_back_and_stop_them() {
        use crate::audit::EventKind;
        use crate::limits::{Admission, LimitKind, ServerLimits, acquire};
        use crate::store::RunState;

        let state = state_with_limits(
            None,
            ServerLimits {
                max_active_runs: 1,
                checks_per_day: 1,
                ..Default::default()
            },
        );
        let now = crate::dispatcher::now();

        // One slot, one run executing: a second run waits, planned.
        let running = running_run(&state, 5).await;
        let waiting = planned_run(&state, 6).await;
        let run = crate::dispatcher::dispatch_ready(&state, 7, &waiting, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, RunState::Planned);
        assert!(
            run.waiting
                .as_ref()
                .unwrap()
                .reason
                .contains("its limit is 1")
        );
        assert!(matches!(
            run.events.last().unwrap().kind,
            EventKind::Waiting { .. }
        ));
        assert!(run.jobs.is_empty(), "nothing started");

        // The running one finishes; the waiting one takes the slot, but
        // today's one GitHub Actions run is spent, so it stops.
        state
            .store
            .transition(7, &running, &[RunState::Executing], &|run| {
                run.status = RunState::ChecksFailed;
            })
            .await
            .unwrap();
        let run = crate::dispatcher::dispatch_ready(&state, 7, &waiting, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, RunState::LimitReached);
        let hit = run.limit.as_ref().unwrap();
        assert_eq!(
            (hit.kind, hit.limit, hit.used),
            (LimitKind::ChecksPerDay, 1, 1)
        );
        assert!(run.waiting.is_none());
        assert!(matches!(
            run.events.last().unwrap().kind,
            EventKind::LimitReached {
                limit: LimitKind::ChecksPerDay,
                ..
            }
        ));

        // A slot is taken atomically: of two runs that haven't started,
        // only the first gets it while it's fresh.
        let first = planned_run(&state, 8).await;
        let second = planned_run(&state, 9).await;
        assert!(matches!(
            acquire(&state, 7, &first, now).await.unwrap(),
            Admission::Admitted
        ));
        assert!(matches!(
            acquire(&state, 7, &second, now).await.unwrap(),
            Admission::Wait(_)
        ));
        assert!(matches!(
            acquire(&state, 7, &first, now).await.unwrap(),
            Admission::Admitted
        ));
        // Taken and never used: after the lease, the slot frees itself.
        assert!(matches!(
            acquire(&state, 7, &second, now + 301).await.unwrap(),
            Admission::Admitted
        ));

        // A run past its time limit stops, whatever its checks are doing.
        let late = running_run(&state, 10).await;
        state
            .store
            .transition(7, &late, &[RunState::Executing], &|run| {
                run.jobs[0].dispatched_at = now - 61 * 60;
            })
            .await
            .unwrap();
        let run = crate::collector::collect(&state, 7, &late, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, RunState::LimitReached);
        let hit = run.limit.as_ref().unwrap();
        assert_eq!(
            (hit.kind, hit.limit),
            (LimitKind::ExecutionTime, 15),
            "the policy's 15 minutes, under the server's 60"
        );
    }

    #[tokio::test]
    async fn infrastructure_failures_retry_within_the_limit_and_failed_checks_never_do() {
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let github = MockServer::start().await;
        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let state = state_with(Some(
            GitHubClient::with_base_urls(base.clone(), base).unwrap(),
        ));
        let app = router(state.clone());
        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
            .mount(&github)
            .await;
        // Runs 950-952 fail while installing dependencies; 960 in its tests.
        for (id, step) in [
            (950, "Install dependencies"),
            (951, "Install dependencies"),
            (952, "Install dependencies"),
            (960, "Unit tests"),
        ] {
            Mock::given(method("GET"))
                .and(path(format!("/repos/octo/app/actions/runs/{id}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "id": id, "event": "workflow_dispatch", "path": ".github/workflows/stackspan-ci.yml",
                    "head_branch": "main", "head_sha": "f".repeat(40), "status": "completed",
                    "conclusion": "failure", "run_attempt": 1,
                    "html_url": format!("https://github.com/octo/app/actions/runs/{id}"),
                    "repository": { "id": 7 }
                })))
                .mount(&github)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/repos/octo/app/actions/runs/{id}/artifacts")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "artifacts": [] })))
                .mount(&github)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/repos/octo/app/actions/runs/{id}/jobs")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "jobs": [
                    { "conclusion": "skipped", "steps": [] },
                    { "conclusion": "failure", "steps": [
                        { "name": "Set up job", "conclusion": "success", "number": 1 },
                        { "name": step, "conclusion": "failure", "number": 4 },
                        { "name": "Post Set up Node.js", "conclusion": "failure", "number": 9 }
                    ] }
                ] })))
                .mount(&github)
                .await;
        }
        for (attempt, id) in [("2", 951), ("3", 952)] {
            Mock::given(method("POST"))
                .and(path("/repos/octo/app/actions/workflows/stackspan-ci.yml/dispatches"))
                .and(body_partial_json(json!({ "inputs": { "tool": "unit_tests", "attempt": attempt } })))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "workflow_run_id": id, "html_url": format!("https://github.com/octo/app/actions/runs/{id}")
                })))
                .expect(1)
                .mount(&github)
                .await;
        }
        let cookie = format!(
            "stackspan_session={}",
            session_key().encode(&OnboardingSession::new(
                42,
                7,
                "octo/app".into(),
                "main".into(),
                "octo".into()
            ))
        );
        let latest = |run: &crate::store::StoredRun| {
            run.jobs
                .iter()
                .map(|j| {
                    (
                        j.attempt,
                        j.status,
                        j.failure.as_ref().map(|f| (f.class, f.retry)),
                    )
                })
                .collect::<Vec<_>>()
        };
        use crate::store::RunState;
        use stackspan_core::dispatch::JobStatus::{Dispatched, Failed};
        use stackspan_core::failure::FailureClass::{CheckFailed, Infrastructure};

        // The recommended policy allows one automatic retry per check.
        let run_id = running_run(&state, 5).await;
        let run = crate::collector::collect(&state, 7, &run_id, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, RunState::Executing);
        assert_eq!(
            latest(&run),
            [
                (1, Failed, Some((Infrastructure, true))),
                (2, Dispatched, None)
            ]
        );
        assert_eq!(
            run.jobs[0].failure.as_ref().unwrap().step.as_deref(),
            Some("Install dependencies")
        );
        // The retry failed the same way: the limit is spent, so it stops.
        let run = crate::collector::collect(&state, 7, &run_id, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, RunState::ChecksFailed);
        assert_eq!(latest(&run)[1], (2, Failed, Some((Infrastructure, false))));
        // A person can still try again.
        let uri = format!("/repositories/7/runs/{run_id}/retry");
        let retried = post(&app, &uri, &cookie, json!({ "node_id": "unit_tests" })).await;
        assert_eq!(retried.status(), StatusCode::OK);
        let run = json_body(retried).await["run"].clone();
        assert_eq!(run["status"], "executing");
        assert_eq!(run["jobs"][1]["failure"]["retried_by"], "octo");
        assert_eq!(
            (
                run["jobs"][2]["attempt"].as_u64(),
                run["jobs"][2]["status"].as_str()
            ),
            (Some(3), Some("dispatched"))
        );
        // Asking twice doesn't start two.
        let twice = post(&app, &uri, &cookie, json!({ "node_id": "unit_tests" })).await;
        assert_eq!(twice.status(), StatusCode::CONFLICT);

        // A failed test is the pull request's to fix: no retry either way.
        let failing = running_run(&state, 6).await;
        state
            .store
            .transition(7, &failing, &[RunState::Executing], &|run| {
                run.jobs[0].workflow_run_id = Some(960)
            })
            .await
            .unwrap();
        let run = crate::collector::collect(&state, 7, &failing, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, RunState::ChecksFailed);
        assert_eq!(latest(&run), [(1, Failed, Some((CheckFailed, false)))]);
        let refused = post(
            &app,
            &format!("/repositories/7/runs/{failing}/retry"),
            &cookie,
            json!({ "node_id": "unit_tests" }),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert!(
            json_body(refused).await["message"]
                .as_str()
                .unwrap()
                .contains("Push a fix")
        );

        // Both retries are in the first run's history: the policy's, then octo's.
        let run = state.store.run(7, &run_id).await.unwrap().unwrap();
        let retries: Vec<_> = run
            .events
            .iter()
            .filter_map(|e| match &e.kind {
                crate::audit::EventKind::RetryRequested { attempt, .. } => {
                    Some((*attempt, e.actor.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(retries, [(2, None), (3, Some("octo".into()))]);
        let results = run
            .events
            .iter()
            .filter(|e| matches!(e.kind, crate::audit::EventKind::Result { .. }))
            .count();
        assert_eq!(results, 2);
        let failing = state.store.run(7, &failing).await.unwrap().unwrap();
        assert!(matches!(
            &failing.events.last().unwrap().kind,
            crate::audit::EventKind::Refused { action, .. } if action == "retry unit_tests"
        ));
    }

    #[tokio::test]
    async fn a_dispatch_in_progress_is_left_alone() {
        use wiremock::MockServer;

        let github = MockServer::start().await;
        let state = state_with(Some(
            GitHubClient::with_base_urls(
                url::Url::parse(&format!("{}/", github.uri())).unwrap(),
                url::Url::parse(&format!("{}/", github.uri())).unwrap(),
            )
            .unwrap(),
        ));
        let run_id = stuck_run(&state, 30).await;
        let run = crate::dispatcher::dispatch_ready(&state, 7, &run_id, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.status, crate::store::RunState::Dispatching);
        assert_eq!(run.dispatch_claim.unwrap().id, "dead");
        assert!(github.received_requests().await.unwrap().is_empty());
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
    async fn the_catalog_and_configuration_are_public_and_true() {
        let json = |response: axum::response::Response| async move {
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()
        };
        let tools = json(get(app(false), "/tools", None).await).await;
        let names: Vec<_> = tools["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), stackspan_core::plan::TOOLS.len());
        let migration = &tools["tools"][names
            .iter()
            .position(|n| *n == "data_migration_check")
            .unwrap()];
        assert_eq!(migration["workflow"], "stackspan-ci.yml");

        let setup = json(get(app(true), "/integrations", None).await).await;
        assert_eq!(setup["github"]["configured"], true);
        assert_eq!(setup["github"]["app_slug"], "stackspan-dev");
        assert_eq!(setup["store"], "memory");
        assert_eq!(setup["queue"], "in_process");
        assert!(setup["model"].is_null() && setup["demo"].is_null());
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
            location.starts_with("https://github.com/apps/stackspan-dev/installations/new?state=")
        );

        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        let state = location.split("state=").nth(1).unwrap();
        assert!(cookie.starts_with(&format!("stackspan_gh_state={state};")));
        assert!(
            cookie.contains("HttpOnly")
                && cookie.contains("Secure")
                && cookie.contains("SameSite=Lax")
        );
    }

    /// Connects an app that was already installed, with no installation id in
    /// the callback.
    #[tokio::test]
    async fn sign_in_connects_an_existing_installation() {
        let start = get(app(true), "/github/connect", None).await;
        assert!(
            location(&start).starts_with("https://github.com/login/oauth/authorize?client_id=")
        );
        assert!(
            start.headers()[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .starts_with("stackspan_gh_state=")
        );

        let (_github, app) = mock_github().await;
        let uri = "/github/setup?code=c&state=s";
        let forged = get(app.clone(), uri, None).await;
        assert_eq!(location(&forged), format!("{CONNECT_PAGE}invalid_state"));
        let response = get(app.clone(), uri, Some("stackspan_gh_state=s")).await;
        assert_eq!(location(&response), format!("{CONNECT_PAGE}connected"));
        let session = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|c| c.to_str().ok())
            .find(|c| c.starts_with("stackspan_session=") && !c.contains("Max-Age=0"))
            .and_then(|c| c.split(';').next())
            .unwrap()
            .to_owned();
        let me = json_body(get(app.clone(), "/session", Some(&session)).await).await;
        assert_eq!(me["repository"], "octo/storefront");

        let declined = "/github/setup?error=access_denied&state=s";
        let response = get(app, declined, Some("stackspan_gh_state=s")).await;
        assert_eq!(
            location(&response),
            format!("{CONNECT_PAGE}authorization_failed")
        );
    }

    /// Mounts installations the signed-in user can see, as (id, repositories).
    async fn sign_in_with(
        installations: &[(u64, &[u64])],
        installed: Option<u64>,
    ) -> (String, axum::Router, String) {
        use serde_json::json;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};

        let (github, app) = mock_github().await;
        let mount = |route: String, body: serde_json::Value| {
            Mock::given(method("GET"))
                .and(path(route))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .with_priority(1)
                .mount(&github)
        };
        let listed: Vec<_> = installations
            .iter()
            .map(|(id, _)| {
                json!({ "id": id, "account": { "login": "octo", "type": "User" },
                    "repository_selection": "selected", "html_url": "https://github.com/x" })
            })
            .collect();
        mount(
            "/user/installations".into(),
            json!({ "installations": listed }),
        )
        .await;
        for (id, repositories) in installations {
            let repositories: Vec<_> = repositories
                .iter()
                .map(|r| {
                    json!({ "id": r, "full_name": format!("octo/r{r}"), "private": true,
                        "default_branch": "main", "html_url": "https://github.com/x" })
                })
                .collect();
            mount(
                format!("/user/installations/{id}/repositories"),
                json!({ "repositories": repositories }),
            )
            .await;
        }
        let uri = match installed {
            Some(id) => format!("/github/setup?code=c&installation_id={id}&state=s"),
            None => "/github/setup?code=c&state=s".to_owned(),
        };
        let response = get(app.clone(), &uri, Some("stackspan_gh_state=s")).await;
        let result = location(&response)
            .trim_start_matches(CONNECT_PAGE)
            .to_owned();
        (result, app, kept_cookies(&response))
    }

    /// The cookies a browser would send back after this response.
    fn kept_cookies(response: &axum::response::Response) -> String {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|c| c.to_str().ok())
            .filter(|c| !c.contains("Max-Age=0"))
            .filter_map(|c| c.split(';').next())
            .collect::<Vec<_>>()
            .join("; ")
    }

    #[tokio::test]
    async fn sign_in_never_guesses_between_repositories() {
        let result = async |installations: &[(u64, &[u64])], installed| {
            sign_in_with(installations, installed).await.0
        };
        assert_eq!(result(&[], None).await, "not_installed");
        assert_eq!(result(&[(1, &[])], None).await, "no_repository");
        assert_eq!(result(&[(1, &[]), (2, &[20])], None).await, "connected");
        let several: &[(u64, &[u64])] = &[(1, &[10, 11]), (2, &[20])];
        assert_eq!(result(several, None).await, "multiple_repositories");
        // After an install, the repository just chosen on GitHub is the answer.
        assert_eq!(result(several, Some(2)).await, "connected");
        assert_eq!(result(several, Some(1)).await, "multiple_repositories");
        let other = result(several, Some(3)).await;
        assert_eq!(other, "installation_not_accessible");
    }

    #[tokio::test]
    async fn a_person_picks_a_repository_and_can_switch() {
        use serde_json::json;
        let choose = |id: u64| json!({ "repository_id": id });
        let (result, app, choices) = sign_in_with(&[(1, &[10]), (2, &[20])], None).await;
        assert_eq!(result, "multiple_repositories");
        // Nothing is connected until they choose.
        let before = get(app.clone(), "/session", Some(&choices)).await;
        assert_eq!(before.status(), StatusCode::UNAUTHORIZED);
        let listed =
            json_body(get(app.clone(), "/github/repositories", Some(&choices)).await).await;
        assert_eq!(
            listed,
            json!({ "more": false, "repositories": [
                { "id": 10, "repository": "octo/r10" }, { "id": 20, "repository": "octo/r20" }
            ] })
        );

        for id in [20, 10] {
            let chosen = post(&app, "/github/repositories", &choices, choose(id)).await;
            assert_eq!(chosen.status(), StatusCode::OK);
            let session = kept_cookies(&chosen);
            let me = json_body(get(app.clone(), "/session", Some(&session)).await).await;
            assert_eq!(me["repository_id"], id);
            assert_eq!(me["login"], "octo-maintainer");
            // Only the chosen repository: the other one needs a switch.
            let other = format!("/repositories/{}/runs", 30 - id);
            let refused = get(app.clone(), &other, Some(&session)).await;
            assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        }

        // Not theirs, or not signed in.
        let outside = post(&app, "/github/repositories", &choices, choose(99)).await;
        assert_eq!(outside.status(), StatusCode::FORBIDDEN);
        assert!(outside.headers().get(header::SET_COOKIE).is_none());
        for cookie in ["", "stackspan_choices=abc.def"] {
            let refused = post(&app, "/github/repositories", cookie, choose(10)).await;
            assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
            let none =
                json_body(get(app.clone(), "/github/repositories", Some(cookie)).await).await;
            assert_eq!(none["repositories"], json!([]));
        }
    }

    #[tokio::test]
    async fn install_is_unavailable_until_configured() {
        let response = get(app(false), "/github/install", None).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// Where a redirect points.
    fn location(response: &axum::response::Response) -> &str {
        response.headers()[header::LOCATION].to_str().unwrap()
    }

    const WEBHOOK_SECRET: &[u8] = b"webhook-test-secret";
    const CONNECT_PAGE: &str = "http://localhost:3000/dashboard/repositories/connect?result=";

    #[tokio::test]
    async fn callback_rejects_a_missing_or_wrong_state() {
        let uri = "/github/setup?code=c&installation_id=1&setup_action=install&state=abc";
        let missing = get(app(true), uri, None).await;
        assert_eq!(missing.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&missing), format!("{CONNECT_PAGE}invalid_state"));

        let wrong = get(app(true), uri, Some("stackspan_gh_state=xyz")).await;
        assert_eq!(location(&wrong), format!("{CONNECT_PAGE}invalid_state"));
        assert!(
            wrong
                .headers()
                .get_all(header::SET_COOKIE)
                .iter()
                .all(|c| { !c.to_str().unwrap().starts_with("stackspan_session=") })
        );
    }

    #[tokio::test]
    async fn callback_reports_a_pending_org_approval() {
        let uri = "/github/setup?setup_action=request&state=abc";
        let response = get(app(true), uri, Some("stackspan_gh_state=abc")).await;
        assert_eq!(
            location(&response),
            format!("{CONNECT_PAGE}pending_approval")
        );
    }

    #[tokio::test]
    async fn callback_reports_an_unconfigured_server() {
        let response = get(app(false), "/github/setup?state=abc", None).await;
        assert_eq!(
            location(&response),
            format!("{CONNECT_PAGE}github_not_configured")
        );
    }

    #[tokio::test]
    async fn templates_need_a_valid_session() {
        let none = get(app(true), "/github/templates", None).await;
        assert_eq!(none.status(), StatusCode::UNAUTHORIZED);

        let forged = get(
            app(true),
            "/github/templates",
            Some("stackspan_session=abc.def"),
        )
        .await;
        assert_eq!(forged.status(), StatusCode::UNAUTHORIZED);

        // Signed with a different key: rejected too.
        let other = SessionKey::new(&[9u8; 32]).unwrap();
        let session =
            OnboardingSession::new(1, 2, "octo/storefront".into(), "main".into(), "octo".into());
        let cookie = format!("stackspan_session={}", other.encode(&session));
        let wrong_key = get(app(true), "/github/templates", Some(&cookie)).await;
        assert_eq!(wrong_key.status(), StatusCode::UNAUTHORIZED);
    }

    /// A browser that connected with an older version still holds a session
    /// cookie on `Path=/github`, and sends it first on `/github/...` requests.
    #[tokio::test]
    async fn a_stale_cookie_does_not_hide_a_valid_session() {
        let (_github, app) = mock_github().await;
        let session = install(&app).await;
        let stale = SessionKey::new(&[9u8; 32])
            .unwrap()
            .encode(&OnboardingSession::new(
                1,
                2,
                "octo/old".into(),
                "main".into(),
                "octo".into(),
            ));
        let both = format!("stackspan_session={stale}; {session}");
        let check = get(app.clone(), "/github/templates", Some(&both)).await;
        assert_eq!(check.status(), StatusCode::OK);
        assert_eq!(json_body(check).await["repository"], "octo/storefront");
        let me = get(app, "/session", Some(&both)).await;
        assert_eq!(me.status(), StatusCode::OK);
    }

    /// A mock GitHub where `octo` installed the app on `octo/storefront`
    /// (installation 42, repository 7), whose default branch has only
    /// `stackspan.policy.yml`, and the app wired to it. Keep the server alive for
    /// the whole test: dropping it shuts the mock down.
    async fn mock_github() -> (wiremock::MockServer, axum::Router) {
        use serde_json::{Value, json};
        use wiremock::matchers::{header, method, path};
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
            ("GET", "/user", 200, json!({ "login": "octo-maintainer" })),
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
                "/repos/octo/storefront/contents/stackspan.policy.yml",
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
        // The raw file, for requests that ask for it.
        Mock::given(method("GET"))
            .and(path("/repos/octo/storefront/contents/stackspan.policy.yml"))
            .and(header("accept", "application/vnd.github.raw+json"))
            .respond_with(ResponseTemplate::new(200).set_body_string(include_str!(
                "../../../../templates/repository/stackspan.policy.yml"
            )))
            .with_priority(1)
            .mount(&github)
            .await;

        let base = url::Url::parse(&format!("{}/", github.uri())).unwrap();
        let client = GitHubClient::with_base_urls(base.clone(), base).unwrap();
        (github, app_with(Some(client)))
    }

    /// Runs the install callback and returns the session cookie.
    async fn install(app: &axum::Router) -> String {
        let response = get(
            app.clone(),
            "/github/setup?code=c&installation_id=42&setup_action=install&state=s",
            Some("stackspan_gh_state=s"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&response), format!("{CONNECT_PAGE}connected"));
        let cookies: Vec<String> = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            cookies.len(),
            4,
            "clears the state and the legacy /github session, sets the session and the choices"
        );
        assert!(
            cookies
                .iter()
                .any(|c| c.starts_with("stackspan_session=; Max-Age=0; Path=/github"))
        );
        cookies
            .iter()
            .find(|c| c.starts_with("stackspan_session=") && !c.contains("Max-Age=0"))
            .and_then(|c| c.split(';').next())
            .unwrap()
            .to_owned()
    }

    /// Steps 1 and 2: install callback, session cookie, template check, then a
    /// re-check with the session.
    #[tokio::test]
    async fn install_then_check_templates_end_to_end() {
        let (_github, app) = mock_github().await;
        let session = install(&app).await;

        let me = json_body(get(app.clone(), "/session", Some(&session)).await).await;
        assert_eq!(me["login"], "octo-maintainer");
        assert_eq!(me["repository"], "octo/storefront");

        let check = get(app, "/github/templates", Some(&session)).await;
        assert_eq!(check.status(), StatusCode::OK);
        let body = json_body(check).await;
        assert_eq!(body["repository"], "octo/storefront");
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
                ".github/workflows/stackspan-ci.yml",
                ".github/workflows/stackspan-preview.yml"
            ]
        );
    }

    /// Step 4: save a preview target and compare the repository's variables.
    #[tokio::test]
    async fn pull_request_events_are_verified_deduplicated_and_superseded() {
        use crate::webhook::tests::{payload, sign};
        use serde_json::json;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};

        let (github, app) = mock_github().await;
        // Each first-stage check gets its own workflow run; later ones share 503.
        for (node, id, priority) in [
            ("build", 501, 1),
            ("dependency_scan", 502, 1),
            ("migration_compatibility", 504, 1),
            ("", 503, 10),
        ] {
            let inputs = if node.is_empty() {
                json!({ "sha": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "attempt": "1" })
            } else {
                json!({ "sha": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "attempt": "1", "node_id": node })
            };
            Mock::given(method("POST"))
                .and(path(
                    "/repos/octo/app/actions/workflows/stackspan-ci.yml/dispatches",
                ))
                .and(wiremock::matchers::body_partial_json(
                    json!({ "ref": "main", "inputs": inputs }),
                ))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "workflow_run_id": id, "run_url": "u",
                    "html_url": format!("https://github.com/octo/app/actions/runs/{id}")
                })))
                .with_priority(priority)
                .mount(&github)
                .await;
        }
        // GitHub's results: the build passes with its artifact; the scan is
        // still running the first time it's read, then fails.
        let workflow_run = |id: u64, status: &str, conclusion: Option<&str>| {
            json!({
                "id": id, "event": "workflow_dispatch", "path": ".github/workflows/stackspan-ci.yml",
                "head_branch": "main", "head_sha": "c".repeat(40), "status": status,
                "conclusion": conclusion, "run_attempt": 1,
                "html_url": format!("https://github.com/octo/app/actions/runs/{id}"),
                "repository": { "id": 7 }
            })
        };
        for (id, body, priority, times) in [
            (
                501,
                workflow_run(501, "completed", Some("success")),
                5,
                None,
            ),
            (502, workflow_run(502, "in_progress", None), 1, Some(1)),
            (
                502,
                workflow_run(502, "completed", Some("failure")),
                5,
                None,
            ),
            (
                503,
                workflow_run(503, "completed", Some("success")),
                5,
                None,
            ),
            (
                504,
                workflow_run(504, "completed", Some("success")),
                5,
                None,
            ),
            (
                505,
                workflow_run(505, "completed", Some("success")),
                5,
                None,
            ),
        ] {
            let mock = Mock::given(method("GET"))
                .and(path(format!("/repos/octo/app/actions/runs/{id}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .with_priority(priority);
            let mock = match times {
                Some(n) => mock.up_to_n_times(n),
                None => mock,
            };
            mock.mount(&github).await;
        }
        for id in [501, 502, 503, 504, 505] {
            let artifacts = match id {
                501 => {
                    json!([{ "id": 9, "name": "build-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "digest": "sha256:feed", "size_in_bytes": 100, "expired": false }])
                }
                504 => {
                    json!([{ "id": 77, "name": "stackspan-evidence-migration_compatibility-1", "digest": "sha256:ab", "size_in_bytes": 300, "expired": false }])
                }
                _ => json!([]),
            };
            Mock::given(method("GET"))
                .and(path(format!("/repos/octo/app/actions/runs/{id}/artifacts")))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({ "artifacts": artifacts })),
                )
                .mount(&github)
                .await;
        }
        // Replanning (FR-09): the migration job reports a dropped column in
        // its evidence file; the added check runs with the fixed fixture.
        let report = {
            use std::io::Write;
            let mut out = std::io::Cursor::new(Vec::new());
            let mut zip = zip::ZipWriter::new(&mut out);
            zip.start_file(
                "stackspan-evidence.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"{"schema":1,"details":{"fixture":"baseline","dropped_columns":["orders.legacy_status"]}}"#,
            )
            .unwrap();
            zip.finish().unwrap();
            out.into_inner()
        };
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/artifacts/77/zip"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(report))
            .mount(&github)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/actions/workflows/stackspan-ci.yml/dispatches"))
            .and(wiremock::matchers::body_partial_json(json!({ "ref": "main", "inputs": {
                "node_id": "data_migration_check", "fixture": "production_sample", "attempt": "1"
            } })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "workflow_run_id": 505, "run_url": "u", "html_url": "https://github.com/octo/app/actions/runs/505"
            })))
            .with_priority(1)
            .expect(1)
            .mount(&github)
            .await;
        // GitHub already shows the second commit, so the first run's files
        // can't be evidence for it; the second run's can.
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls/3"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({ "changed_files": 2, "head": { "sha": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" } }),
            ))
            .mount(&github)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls/3/files"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "filename": "db/migrations/0002_orders.sql", "status": "added", "additions": 12, "deletions": 0 },
                { "filename": "src/app.ts", "status": "modified", "additions": 3, "deletions": 1 }
            ])))
            .mount(&github)
            .await;
        // The push from A to B touched a file the pull request no longer
        // changes overall (it put it back), and the migration.
        Mock::given(method("GET"))
            .and(path(format!("/repos/octo/app/compare/{}...{}", "a".repeat(40), "b".repeat(40))))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "status": "ahead",
                "files": [
                    { "filename": "app/page.tsx", "status": "modified", "additions": 1, "deletions": 1 },
                    { "filename": "db/migrations/0002_orders.sql", "status": "modified", "additions": 2, "deletions": 0 }
                ]
            })))
            .expect(1)
            .mount(&github)
            .await;
        let session = install(&app).await;
        let deliver =
            |id: &'static str, event: &'static str, body: Vec<u8>, signature: Option<String>| {
                let app = app.clone();
                async move {
                    let signature = signature.unwrap_or_else(|| sign(WEBHOOK_SECRET, &body));
                    // Both paths reach the same handler; alternate to cover each.
                    let path = if id.ends_with('1') {
                        "/api/webhooks/github"
                    } else {
                        "/webhooks/github"
                    };
                    let request = Request::post(path)
                        .header("x-github-event", event)
                        .header("x-github-delivery", id)
                        .header("x-hub-signature-256", signature)
                        .body(Body::from(body))
                        .unwrap();
                    app.oneshot(request).await.unwrap()
                }
            };
        const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

        let before =
            json_body(get(app.clone(), "/repositories/7/events", Some(&session)).await).await;
        assert_eq!(before["last_event"], serde_json::Value::Null);
        assert_eq!(before["webhooks_configured"], true);

        // A forged signature is refused and changes nothing.
        let forged = deliver(
            "d-0",
            "pull_request",
            payload("opened", 3, A),
            Some(sign(b"wrong", b"x")),
        )
        .await;
        assert_eq!(forged.status(), StatusCode::UNAUTHORIZED);

        assert_eq!(
            deliver("d-ping", "ping", b"{}".to_vec(), None)
                .await
                .status(),
            StatusCode::OK
        );
        let opened =
            json_body(deliver("d-1", "pull_request", payload("opened", 3, A), None).await).await;
        assert_eq!(
            (opened["status"].as_str(), opened["head_sha"].as_str()),
            (Some("recorded"), Some(A))
        );
        assert_eq!(opened["analysis"], "failed");

        // The same delivery again is acknowledged, not applied twice.
        let again =
            json_body(deliver("d-1", "pull_request", payload("opened", 3, A), None).await).await;
        assert_eq!(again["status"], "duplicate");

        let pushed =
            json_body(deliver("d-2", "pull_request", payload("synchronize", 3, B), None).await)
                .await;
        assert_eq!(pushed["superseded"], A);
        assert_eq!(pushed["analysis"], "planned");
        let labeled =
            json_body(deliver("d-3", "pull_request", payload("labeled", 3, B), None).await).await;
        assert_eq!(labeled["status"], "ignored");

        // Each new head commit is a run; the one it replaced is superseded.
        let runs = json_body(get(app.clone(), "/repositories/7/runs", Some(&session)).await).await;
        let runs = runs["runs"].as_array().unwrap().clone();
        assert_eq!(runs.len(), 2);
        assert_eq!(
            (runs[0]["head_sha"].as_str(), runs[0]["status"].as_str()),
            (Some(B), Some("planned"))
        );
        assert_eq!(
            (runs[1]["status"].as_str(), &runs[1]["superseded_by"]),
            (Some("superseded"), &runs[0]["id"])
        );
        let analysis = &runs[0]["analysis"];
        assert_eq!(
            analysis["conditions"][0]["condition"],
            "database_schema_changed"
        );
        assert_eq!(
            analysis["conditions"][0]["files"][0],
            "db/migrations/0002_orders.sql"
        );
        assert_eq!(
            (
                analysis["total_files"].as_u64(),
                analysis["additions"].as_u64()
            ),
            (Some(2), Some(15))
        );
        // What the push changed is listed apart; the policy still matched
        // the whole pull request.
        let push = &analysis["push"];
        assert_eq!(push["before_sha"], A);
        assert_eq!(push["total_files"], 2);
        assert_eq!(push["rewrote_history"], false);
        assert_eq!(push["files"][0]["path"], "app/page.tsx");
        // An opened pull request has no push to compare.
        assert_eq!(runs[1]["analysis"], serde_json::Value::Null);
        // The first run's failure says why, and supersession still won.
        assert!(
            runs[1]["analysis_error"]
                .as_str()
                .unwrap()
                .contains("moved to bbbbbbb")
        );
        // The schema change made its checks mandatory; with no model and no
        // saved policy, the recommended policy planned alone and says so.
        let plan = &runs[0]["plan"];
        let nodes: Vec<&str> = plan["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap())
            .collect();
        assert!(
            nodes.contains(&"migration_compatibility") && nodes.contains(&"build"),
            "{nodes:?}"
        );
        let migration = plan["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "migration_compatibility")
            .unwrap();
        assert_eq!(migration["origin"]["condition"], "database_schema_changed");
        assert_eq!(plan["planner"], "policy");
        assert!(
            plan["corrections"][0]
                .as_str()
                .unwrap()
                .contains("No policy version is saved")
        );
        // Planning again changes nothing: the run is already planned.
        let again = post(
            &app,
            &format!(
                "/repositories/7/runs/{}/plan",
                runs[0]["id"].as_str().unwrap()
            ),
            &session,
            json!({}),
        )
        .await;
        assert_eq!(json_body(again).await["run"]["plan"], *plan);

        // The plan's first stage is dispatched in the background, on the
        // default branch, each job tied to its workflow run.
        let run_id = runs[0]["id"].as_str().unwrap().to_string();
        let uri = format!("/repositories/7/runs/{run_id}");
        let mut dispatched = serde_json::Value::Null;
        for _ in 0..100 {
            dispatched =
                json_body(get(app.clone(), &uri, Some(&session)).await).await["run"].clone();
            if dispatched["status"] == "executing" || dispatched["status"] == "dispatch_failed" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(dispatched["status"], "executing", "{dispatched}");
        let jobs: Vec<(&str, u64)> = dispatched["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|j| {
                (
                    j["node_id"].as_str().unwrap(),
                    j["workflow_run_id"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(jobs, vec![("build", 501), ("dependency_scan", 502)]);
        // Asking again starts nothing new: those nodes are already running.
        let again = post(&app, &format!("{uri}/dispatch"), &session, json!({})).await;
        assert_eq!(
            json_body(again).await["run"]["jobs"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        // Results (FR-08): a workflow_run delivery names the run; the result
        // is read from GitHub. The build's success starts the next stage.
        let finished = |id: u64| {
            serde_json::to_vec(&json!({
                "action": "completed",
                "workflow_run": { "id": id, "conclusion": "success" },
                "repository": { "id": 7, "full_name": "octo/app" },
                "installation": { "id": 42 }
            }))
            .unwrap()
        };
        let wait_for = |check: fn(&serde_json::Value) -> bool| {
            let (app, uri, session) = (app.clone(), uri.clone(), session.clone());
            async move {
                let mut run = serde_json::Value::Null;
                for _ in 0..100 {
                    run = json_body(get(app.clone(), &uri, Some(&session)).await).await["run"]
                        .clone();
                    if check(&run) {
                        return run;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                panic!("run never settled: {run}");
            }
        };
        let response = deliver("wr-2", "workflow_run", finished(501), None).await;
        assert_eq!(json_body(response).await["status"], "collecting");
        let next = wait_for(|run| run["jobs"].as_array().unwrap().len() > 2).await;
        let status_of = |run: &serde_json::Value, node: &str| {
            run["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["node_id"] == node)
                .unwrap()["status"]
                .clone()
        };
        assert_eq!(status_of(&next, "build"), "succeeded");
        assert_eq!(
            status_of(&next, "dependency_scan"),
            "dispatched",
            "still running on GitHub"
        );
        assert_eq!(status_of(&next, "unit_tests"), "dispatched");
        let build = next["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["node_id"] == "build")
            .unwrap();
        assert_eq!(build["evidence"]["artifacts"][0]["digest"], "sha256:feed");
        assert_eq!(build["evidence"]["workflow_sha"], "c".repeat(40));
        // A delivery for a run Stackspan didn't start changes nothing.
        let stranger = deliver("wr-4", "workflow_run", finished(999), None).await;
        assert_eq!(json_body(stranger).await["status"], "ignored");
        // The scan fails: nothing after it can run, so the run stops.
        deliver("wr-6", "workflow_run", finished(502), None).await;
        // The migration check's report revised the plan: revision 2 adds the
        // data migration check and keeps every finished result.
        let revised = wait_for(|run| {
            run["plan"]["revision"] == 2
                && run["status"] == "executing"
                && run["jobs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|j| j["node_id"] == "data_migration_check")
        })
        .await;
        let revision = &revised["revisions"][0];
        assert_eq!(revision["added"], json!(["data_migration_check"]));
        assert_eq!(revision["evidence_node"], "migration_compatibility");
        assert_eq!(revision["workflow_run_id"], 504);
        assert!(
            revision["reason"]
                .as_str()
                .unwrap()
                .contains("orders.legacy_status")
        );
        assert_eq!(status_of(&revised, "build"), "succeeded", "kept");
        let migration = revised["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["node_id"] == "migration_compatibility")
            .unwrap();
        assert_eq!(
            migration["evidence"]["dropped_columns"],
            json!(["orders.legacy_status"])
        );
        let added = revised["plan"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "data_migration_check")
            .unwrap();
        assert_eq!(added["origin"]["kind"], "evidence");
        deliver("wr-8", "workflow_run", finished(505), None).await;
        let done =
            wait_for(|run| run["status"] == "checks_failed" || run["status"] == "checks_passed")
                .await;
        assert_eq!(status_of(&done, "data_migration_check"), "succeeded");
        assert_eq!(done["status"], "checks_failed", "{done}");
        assert_eq!(status_of(&done, "dependency_scan"), "failed");
        assert_eq!(status_of(&done, "unit_tests"), "succeeded");
        assert!(
            !done["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|j| j["node_id"] == "deploy_preview"),
            "the preview waits on the failed scan"
        );
        // Collecting again is a no-op once the run has settled.
        let again = post(&app, &format!("{uri}/collect"), &session, json!({})).await;
        assert_eq!(json_body(again).await["run"]["status"], "checks_failed");

        let id = runs[0]["id"].as_str().unwrap();
        let one = json_body(
            get(
                app.clone(),
                &format!("/repositories/7/runs/{id}"),
                Some(&session),
            )
            .await,
        )
        .await;
        assert_eq!(one["run"]["number"], 3);
        // Analyzing again leaves a superseded run alone.
        let old_id = runs[1]["id"].as_str().unwrap();
        let retry = post(
            &app,
            &format!("/repositories/7/runs/{old_id}/analyze"),
            &session,
            json!({}),
        )
        .await;
        assert_eq!(json_body(retry).await["run"]["status"], "superseded");
        let missing = get(
            app.clone(),
            "/repositories/7/runs/0000000000000-abcdef0",
            Some(&session),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        let odd = get(app.clone(), "/repositories/7/runs/..%2Fx", Some(&session)).await;
        assert_eq!(odd.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            get(app.clone(), "/repositories/8/runs", Some(&session))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );

        let after =
            json_body(get(app.clone(), "/repositories/7/events", Some(&session)).await).await;
        assert_eq!(after["last_event"]["event"]["head_sha"], B);
        assert_eq!(after["last_event"]["superseded"], A);
        assert_eq!(
            get(app, "/repositories/8/events", Some(&session))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn preview_target_end_to_end() {
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, ResponseTemplate};

        let (github, app) = mock_github().await;
        let session = install(&app).await;
        let uri = "/repositories/7/preview-target";

        let empty = json_body(get(app.clone(), uri, Some(&session)).await).await;
        assert_eq!(empty["target"], serde_json::Value::Null);
        assert_eq!(empty["starter"]["branch"], "stackspan-preview");
        assert_eq!(empty["default_branch"], "main");

        // The repository's default branch is refused, with the field named.
        let mut target = json!({
            "region": "us-east-1",
            "amplify_app_id": "d1a2b3c4d5e6f7",
            "branch": "main",
            "role_arn": "arn:aws:iam::123456789012:role/stackspan-preview",
            "health_path": "/api/health",
        });
        let refused = post(&app, uri, &session, json!({ "target": target })).await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json_body(refused).await["issues"][0]["field"], "branch");

        // Before the app has the Variables permission, GitHub refuses the token.
        for name in ["actions_variables", "variables"] {
            Mock::given(method("POST"))
                .and(path("/app/installations/42/access_tokens"))
                .and(body_partial_json(
                    json!({ "permissions": { name: "read" } }),
                ))
                .respond_with(ResponseTemplate::new(422))
                .with_priority(1)
                .up_to_n_times(1)
                .mount(&github)
                .await;
        }
        target["branch"] = json!("stackspan-preview");
        let saved = post(&app, uri, &session, json!({ "target": target })).await;
        assert_eq!(saved.status(), StatusCode::OK);
        let saved = json_body(saved).await;
        assert_eq!(
            saved["target"]["preview_url"],
            "https://stackspan-preview.d1a2b3c4d5e6f7.amplifyapp.com"
        );
        assert_eq!(saved["target"]["updated_by"], "octo-maintainer");
        assert_eq!(saved["variables"]["status"], "missing_permission");

        // With the permission, and one variable set to something else.
        Mock::given(method("POST"))
            .and(path("/app/installations/42/access_tokens"))
            .and(body_partial_json(
                json!({ "permissions": { "actions_variables": "read" } }),
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "vars" })))
            .with_priority(1)
            .mount(&github)
            .await;
        let variables = |region: &str| {
            json!({ "total_count": 2, "variables": [
                { "name": "STACKSPAN_AWS_REGION", "value": region },
                { "name": "STACKSPAN_AMPLIFY_APP_ID", "value": "d1a2b3c4d5e6f7" },
            ]})
        };
        Mock::given(method("GET"))
            .and(path("/repos/octo/storefront/actions/variables"))
            .respond_with(ResponseTemplate::new(200).set_body_json(variables("us-west-2")))
            .up_to_n_times(1)
            .mount(&github)
            .await;
        let check =
            json_body(get(app.clone(), &format!("{uri}/variables"), Some(&session)).await).await;
        assert_eq!(check["variables"]["status"], "checked");
        assert_eq!(check["variables"]["ready"], false);
        let region = &check["variables"]["variables"][0];
        assert_eq!(
            (&region["name"], &region["actual"], &region["matches"]),
            (
                &json!("STACKSPAN_AWS_REGION"),
                &json!("us-west-2"),
                &json!(false)
            )
        );

        // The saved target comes back on the next load.
        Mock::given(method("GET"))
            .and(path("/repos/octo/storefront/actions/variables"))
            .respond_with(ResponseTemplate::new(200).set_body_json(variables("us-east-1")))
            .mount(&github)
            .await;
        let loaded = json_body(get(app.clone(), uri, Some(&session)).await).await;
        assert_eq!(loaded["target"]["branch"], "stackspan-preview");
        assert_eq!(loaded["target"]["valid"], true);
        let statuses = loaded["variables"]["variables"].as_array().unwrap();
        assert_eq!(statuses.iter().filter(|v| v["matches"] == true).count(), 2);

        // Another repository's target is out of reach.
        let other = get(app, "/repositories/8/preview-target", Some(&session)).await;
        assert_eq!(other.status(), StatusCode::FORBIDDEN);
    }

    /// Step 3: load, validate and save policy versions.
    #[tokio::test]
    async fn policy_editor_end_to_end() {
        use serde_json::json;

        let (_github, app) = mock_github().await;
        let session = install(&app).await;

        let me = json_body(get(app.clone(), "/session", Some(&session)).await).await;
        assert_eq!(me["repository_id"], 7);
        assert_eq!(me["login"], "octo-maintainer");

        // Nothing saved yet: the repository's own file is offered.
        let listing = get(app.clone(), "/repositories/7/policies", Some(&session)).await;
        assert_eq!(listing.status(), StatusCode::OK);
        let listing = json_body(listing).await;
        assert_eq!(listing["versions"], json!([]));
        assert_eq!(listing["repository_file"]["status"], "found");
        let mut draft = listing["repository_file"]["policy"].clone();

        // An invalid draft is explained, field by field, and not saved.
        draft["release"]["required_checks"] = json!(["unit_tests"]);
        let checked = post(
            &app,
            "/repositories/7/policies/validate",
            &session,
            draft.clone(),
        )
        .await;
        let checked = json_body(checked).await;
        assert_eq!(checked["valid"], false);
        assert_eq!(checked["issues"][0]["field"], "required_checks");
        let refused = post(
            &app,
            "/repositories/7/policies",
            &session,
            json!({ "expected_version": null, "policy": draft }),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // A valid draft becomes version 1, recorded with who saved it.
        let starter = listing["starter"].clone();
        let saved = post(
            &app,
            "/repositories/7/policies",
            &session,
            json!({ "expected_version": null, "policy": starter }),
        )
        .await;
        assert_eq!(saved.status(), StatusCode::CREATED);
        let saved = json_body(saved).await;
        assert_eq!(saved["version"]["version"], 1);
        assert_eq!(saved["version"]["created_by"], "octo-maintainer");

        // Saving again from the same starting point is a conflict.
        let stale = post(
            &app,
            "/repositories/7/policies",
            &session,
            json!({ "expected_version": null, "policy": listing["starter"] }),
        )
        .await;
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(stale).await["current_version"], 1);

        // Once saved, the listing shows versions and stops reading the file.
        let listing =
            json_body(get(app.clone(), "/repositories/7/policies", Some(&session)).await).await;
        assert_eq!(listing["versions"].as_array().unwrap().len(), 1);
        assert!(listing["repository_file"].is_null());

        // Another repository's id is refused, and so is a non-JSON body.
        let other = get(app.clone(), "/repositories/8/policies", Some(&session)).await;
        assert_eq!(other.status(), StatusCode::FORBIDDEN);
        let form = app
            .clone()
            .oneshot(
                Request::post("/repositories/7/policies")
                    .header(header::COOKIE, &session)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from("expected_version=1"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(form.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }

    #[tokio::test]
    async fn cors_allows_only_the_dashboard() {
        let preflight = |origin: &'static str| {
            Request::builder()
                .method("OPTIONS")
                .uri("/repositories/7/policies")
                .header(header::ORIGIN, origin)
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
                .body(Body::empty())
                .unwrap()
        };
        let allowed = app(true)
            .oneshot(preflight("http://localhost:3000"))
            .await
            .unwrap();
        assert_eq!(
            allowed.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "http://localhost:3000"
        );
        assert_eq!(
            allowed.headers()[header::ACCESS_CONTROL_ALLOW_CREDENTIALS],
            "true"
        );

        let other = app(true)
            .oneshot(preflight("https://evil.example"))
            .await
            .unwrap();
        assert!(
            other
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none()
        );
    }

    async fn post(
        app: &axum::Router,
        uri: &str,
        cookie: &str,
        body: serde_json::Value,
    ) -> axum::response::Response {
        app.clone()
            .oneshot(
                Request::post(uri)
                    .header(header::COOKIE, cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    async fn json_body(response: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}
