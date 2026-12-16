//! Integration tests: the full callback verification against a mock GitHub.
//! Files in `tests/` only see the crate's public API, like any other user.

use serde_json::json;
use stackspan_github::{
    AppPrivateKey, GitHubAppConfig, GitHubClient, GitHubError, Secret, user_access,
};
use url::Url;
use wiremock::matchers::{body_string_contains, header, method, path};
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

async fn mock_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .and(body_string_contains("code=good-code"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "access_token": "user-token", "token_type": "bearer" })),
        )
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("authorization", "Bearer user-token"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "login": "octo-maintainer" })),
        )
        .mount(server)
        .await;
}

async fn mock_installations(server: &MockServer, ids: &[u64]) {
    let installations: Vec<_> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "account": { "login": "octo", "type": "User" },
                "repository_selection": "selected",
                "html_url": format!("https://github.com/settings/installations/{id}")
            })
        })
        .collect();
    Mock::given(method("GET"))
        .and(path("/user/installations"))
        .and(header("authorization", "Bearer user-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_count": installations.len(),
            "installations": installations
        })))
        .mount(server)
        .await;
}

async fn mock_repositories(server: &MockServer, id: u64, names: &[&str]) {
    let repositories: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            json!({
                "id": i + 1,
                "full_name": format!("octo/{name}"),
                "private": true,
                "default_branch": "main",
                "html_url": format!("https://github.com/octo/{name}")
            })
        })
        .collect();
    Mock::given(method("GET"))
        .and(path(format!("/user/installations/{id}/repositories")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_count": repositories.len(),
            "repositories": repositories
        })))
        .mount(server)
        .await;
}

#[tokio::test]
async fn lists_every_repository_with_the_new_install_first() {
    let server = MockServer::start().await;
    mock_token(&server).await;
    mock_installations(&server, &[41, 42]).await;
    mock_repositories(&server, 41, &["docs", "site"]).await;
    mock_repositories(&server, 42, &["storefront"]).await;

    let access = user_access(&client(&server), &config(), "good-code", Some(42))
        .await
        .unwrap();

    assert_eq!(access.user, "octo-maintainer");
    let repositories: Vec<_> = access
        .repositories()
        .map(|(installation, r)| (installation, r.full_name.as_str()))
        .collect();
    assert_eq!(
        repositories,
        [
            (42, "octo/storefront"),
            (41, "octo/docs"),
            (41, "octo/site")
        ]
    );
}

/// 41's repositories can't be listed: nothing is mounted for it.
#[tokio::test]
async fn one_unreadable_installation_does_not_hide_the_others() {
    let server = MockServer::start().await;
    mock_token(&server).await;
    mock_installations(&server, &[41, 42]).await;
    mock_repositories(&server, 42, &["storefront"]).await;
    let (client, config) = (client(&server), config());

    let access = user_access(&client, &config, "good-code", None)
        .await
        .unwrap();
    assert_eq!(access.repositories().count(), 1);

    // But the one the user just installed has to be readable.
    assert!(
        user_access(&client, &config, "good-code", Some(41))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn rejects_an_installation_the_user_cannot_see() {
    let server = MockServer::start().await;
    mock_token(&server).await;
    mock_installations(&server, &[42]).await;

    // Someone edited installation_id in the callback URL.
    let error = user_access(&client(&server), &config(), "good-code", Some(99))
        .await
        .unwrap_err();

    assert!(matches!(error, GitHubError::InstallationNotAccessible(99)));
}

#[tokio::test]
async fn reports_a_bad_code() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "error": "bad_verification_code",
            "error_description": "The code passed is incorrect or expired."
        })))
        .mount(&server)
        .await;

    let error = user_access(&client(&server), &config(), "stale-code", Some(42))
        .await
        .unwrap_err();

    assert!(matches!(error, GitHubError::OAuth(ref code) if code == "bad_verification_code"));
}
