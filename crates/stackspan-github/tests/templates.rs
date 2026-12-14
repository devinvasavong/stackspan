//! Step 2 against a mock GitHub: the app token request and file checks.

use serde_json::json;
use stackspan_github::{AppPrivateKey, GitHubAppConfig, GitHubClient, Secret};
use url::Url;
use wiremock::matchers::{body_partial_json, header, header_regex, method, path, query_param};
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

async fn mock_installation_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        // A JWT is three base64url parts separated by dots.
        .and(header_regex(
            "authorization",
            r"^Bearer [\w-]+\.[\w-]+\.[\w-]+$",
        ))
        // The token must be narrowed to one repository and read-only contents.
        .and(body_partial_json(json!({
            "repository_ids": [7],
            "permissions": { "contents": "read" }
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "token": "installation-token",
            "expires_at": "2026-12-14T13:00:00Z"
        })))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn requests_a_token_scoped_to_one_repository() {
    let server = MockServer::start().await;
    mock_installation_token(&server).await;

    client(&server)
        .repository_read_token(&config(), 42, 7)
        .await
        .unwrap();
    // `.expect(1)` above is verified when the server is dropped.
}

#[tokio::test]
async fn checks_files_on_the_default_branch() {
    let server = MockServer::start().await;
    mock_installation_token(&server).await;
    Mock::given(method("GET"))
        .and(path(
            "/repos/octo/storefront/contents/.github/workflows/stackspan-ci.yml",
        ))
        .and(query_param("ref", "main"))
        .and(header("authorization", "Bearer installation-token"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({ "type": "file", "path": ".github/workflows/stackspan-ci.yml" }),
            ),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/storefront/contents/.github"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([{ "type": "dir", "name": "workflows" }])),
        )
        .mount(&server)
        .await;
    // Anything else is a 404, like a missing file on GitHub.

    let client = client(&server);
    let token = client
        .repository_read_token(&config(), 42, 7)
        .await
        .unwrap();
    let exists = |path: &'static str| {
        let (client, token) = (&client, &token);
        async move {
            client
                .file_exists(token, "octo/storefront", path, "main")
                .await
                .unwrap()
        }
    };

    assert!(exists(".github/workflows/stackspan-ci.yml").await);
    assert!(!exists("stackspan.policy.yml").await, "missing file");
    assert!(!exists(".github").await, "a directory is not a file");
}

#[tokio::test]
async fn rejects_a_malformed_repository_name() {
    let server = MockServer::start().await;
    mock_installation_token(&server).await;
    let client = client(&server);
    let token = client
        .repository_read_token(&config(), 42, 7)
        .await
        .unwrap();

    let result = client
        .file_exists(&token, "no-slash", "stackspan.policy.yml", "main")
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn reads_a_text_file_or_reports_it_missing() {
    let server = MockServer::start().await;
    mock_installation_token(&server).await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/storefront/contents/stackspan.policy.yml"))
        .and(query_param("ref", "main"))
        .and(header("accept", "application/vnd.github.raw+json"))
        .respond_with(ResponseTemplate::new(200).set_body_string("version: 1\n"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/storefront/contents/huge.yml"))
        .respond_with(ResponseTemplate::new(200).set_body_string("x".repeat(70 * 1024)))
        .mount(&server)
        .await;

    let client = client(&server);
    let token = client
        .repository_read_token(&config(), 42, 7)
        .await
        .unwrap();
    let read = |path: &'static str| {
        let (client, token) = (&client, &token);
        async move {
            client
                .read_text_file(token, "octo/storefront", path, "main")
                .await
        }
    };

    assert_eq!(
        read("stackspan.policy.yml").await.unwrap().as_deref(),
        Some("version: 1\n")
    );
    assert_eq!(read("missing.yml").await.unwrap(), None);
    assert!(
        read("huge.yml").await.is_err(),
        "oversized files are refused"
    );
}
