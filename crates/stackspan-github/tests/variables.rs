//! Step 4 against a mock GitHub: a variables-only token and the variable list.

use serde_json::json;
use stackspan_github::{AppPrivateKey, GitHubAppConfig, GitHubClient, GitHubError, Secret};
use url::Url;
use wiremock::matchers::{body_partial_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn config() -> GitHubAppConfig {
    GitHubAppConfig {
        app_slug: "stackspan-dev".into(),
        client_id: "Iv1.test".into(),
        client_secret: Secret::new("test-secret"),
        private_key: AppPrivateKey::from_pem(include_bytes!("fixtures/test-app-key.pem")).unwrap(),
    }
}

fn client(server: &MockServer) -> GitHubClient {
    let base = Url::parse(&format!("{}/", server.uri())).unwrap();
    GitHubClient::with_base_urls(base.clone(), base).unwrap()
}

#[tokio::test]
async fn asks_only_for_variables_on_one_repository() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .and(body_partial_json(json!({
            "repository_ids": [7],
            "permissions": { "actions_variables": "read" }
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .expect(1)
        .mount(&server)
        .await;
    client(&server)
        .repository_variables_token(&config(), 42, 7)
        .await
        .unwrap();
}

#[tokio::test]
async fn falls_back_to_the_older_permission_name() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .and(body_partial_json(
            json!({ "permissions": { "actions_variables": "read" } }),
        ))
        .respond_with(ResponseTemplate::new(422))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .and(body_partial_json(
            json!({ "permissions": { "variables": "read" } }),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .expect(1)
        .mount(&server)
        .await;
    client(&server)
        .repository_variables_token(&config(), 42, 7)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_missing_permission_is_reported_as_422() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "message": "The permissions requested are not granted to this installation."
        })))
        .mount(&server)
        .await;
    let error = client(&server)
        .repository_variables_token(&config(), 42, 7)
        .await
        .unwrap_err();
    assert!(
        matches!(error, GitHubError::Api { status: 422, .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn reads_every_page_of_variables() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .mount(&server)
        .await;
    let page = |range: std::ops::Range<usize>| {
        let variables: Vec<_> = range
            .map(|i| json!({ "name": format!("V{i}"), "value": format!("{i}"), "created_at": "x", "updated_at": "x" }))
            .collect();
        ResponseTemplate::new(200)
            .set_body_json(json!({ "total_count": 31, "variables": variables }))
    };
    for (number, range) in [("1", 0..30), ("2", 30..31)] {
        Mock::given(method("GET"))
            .and(path("/repos/octo/storefront/actions/variables"))
            .and(query_param("page", number))
            .and(query_param("per_page", "30"))
            .and(header("authorization", "Bearer t"))
            .respond_with(page(range))
            .expect(1)
            .mount(&server)
            .await;
    }
    let github = client(&server);
    let token = github
        .repository_variables_token(&config(), 42, 7)
        .await
        .unwrap();
    let variables = github
        .repository_variables(&token, "octo/storefront")
        .await
        .unwrap();
    assert_eq!(variables.len(), 31);
    assert_eq!(
        (variables[30].name.as_str(), variables[30].value.as_str()),
        ("V30", "30")
    );

    let bad = github.repository_variables(&token, "octo/../x").await;
    assert!(matches!(bad, Err(GitHubError::InvalidRepositoryName(_))));
}
