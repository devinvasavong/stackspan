//! Change analysis input against a mock GitHub: a pull-requests-only token
//! and the changed files, paged and capped.

use intent_github::{AppPrivateKey, GitHubAppConfig, GitHubClient, Secret};
use serde_json::json;
use url::Url;
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn config() -> GitHubAppConfig {
    GitHubAppConfig {
        app_slug: "intent-dev".into(),
        client_id: "Iv1.test".into(),
        client_secret: Secret::new("test-secret"),
        private_key: AppPrivateKey::from_pem(include_bytes!("fixtures/test-app-key.pem")).unwrap(),
    }
}

fn client(server: &MockServer) -> GitHubClient {
    let base = Url::parse(&format!("{}/", server.uri())).unwrap();
    GitHubClient::with_base_urls(base.clone(), base).unwrap()
}

fn files(range: std::ops::Range<usize>) -> serde_json::Value {
    range
        .map(|i| json!({ "filename": format!("src/f{i}.ts"), "status": "modified", "additions": 1, "deletions": 0, "patch": "@@" }))
        .collect()
}

#[tokio::test]
async fn reads_pages_up_to_the_limit_and_the_head_commit() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .and(body_partial_json(
            json!({ "repository_ids": [7], "permissions": { "pull_requests": "read" } }),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/app/pulls/5"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "changed_files": 250, "head": { "sha": "abc" } })),
        )
        .mount(&server)
        .await;
    for (page, range) in [("1", 0..100), ("2", 100..200)] {
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls/5/files"))
            .and(query_param("page", page))
            .respond_with(ResponseTemplate::new(200).set_body_json(files(range)))
            .expect(1)
            .mount(&server)
            .await;
    }

    let github = client(&server);
    let token = github.pull_request_token(&config(), 42, 7).await.unwrap();
    let read = github
        .pull_request_files(&token, "octo/app", 5, 150)
        .await
        .unwrap();
    assert_eq!(
        (read.head_sha.as_str(), read.changed_files, read.files.len()),
        ("abc", 250, 150)
    );
    assert_eq!(read.files[149].filename, "src/f149.ts");
    assert!(
        github
            .pull_request_files(&token, "octo/../x", 5, 10)
            .await
            .is_err()
    );
}
