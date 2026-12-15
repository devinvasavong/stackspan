//! Change analysis input against a mock GitHub: a pull-requests-only token
//! and the changed files, paged and capped.

use serde_json::json;
use stackspan_github::{AppPrivateKey, GitHubAppConfig, GitHubClient, Secret};
use url::Url;
use wiremock::matchers::{body_partial_json, method, path, query_param};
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

#[tokio::test]
async fn dispatches_on_the_given_ref_and_reads_the_run() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .and(body_partial_json(
            json!({ "repository_ids": [7], "permissions": { "actions": "write" } }),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/octo/app/actions/workflows/stackspan-ci.yml/dispatches"))
        .and(body_partial_json(json!({ "ref": "main", "inputs": { "tool": "build" }, "return_run_details": true })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "workflow_run_id": 99, "run_url": "u", "html_url": "https://github.com/octo/app/actions/runs/99"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let github = client(&server);
    let token = github.actions_token(&config(), 42, 7).await.unwrap();
    let inputs = std::collections::BTreeMap::from([("tool", "build".to_string())]);
    let run = github
        .dispatch_workflow(&token, "octo/app", "stackspan-ci.yml", "main", &inputs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.workflow_run_id, 99);
    for (file, git_ref) in [
        ("../x.yml", "main"),
        ("stackspan-ci.yml", "../../etc"),
        ("ci.sh", "main"),
        ("stackspan-ci.yml", "a b"),
    ] {
        assert!(
            github
                .dispatch_workflow(&token, "octo/app", file, git_ref, &inputs)
                .await
                .is_err(),
            "{file} {git_ref}"
        );
    }
}

#[tokio::test]
async fn reads_a_workflow_run_and_its_artifacts() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/app/actions/runs/99"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": 99, "event": "workflow_dispatch", "path": ".github/workflows/stackspan-ci.yml",
            "head_branch": "main", "head_sha": "f00d", "status": "completed", "conclusion": "success",
            "run_attempt": 1, "html_url": "https://github.com/octo/app/actions/runs/99",
            "repository": { "id": 7, "full_name": "octo/app" }, "name": "Stackspan CI"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/app/actions/runs/99/artifacts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_count": 1,
            "artifacts": [{ "id": 5, "name": "build-abc", "digest": "sha256:01", "size_in_bytes": 12, "expired": false }]
        })))
        .mount(&server)
        .await;

    let github = client(&server);
    let token = github.actions_token(&config(), 42, 7).await.unwrap();
    let run = github.workflow_run(&token, "octo/app", 99).await.unwrap();
    assert_eq!(
        (
            run.repository.id,
            run.conclusion.as_deref(),
            run.run_attempt
        ),
        (7, Some("success"), 1)
    );
    let artifacts = github
        .workflow_run_artifacts(&token, "octo/app", 99)
        .await
        .unwrap();
    assert_eq!(artifacts[0].digest.as_deref(), Some("sha256:01"));
    assert!(github.workflow_run(&token, "../x", 99).await.is_err());
}

fn zipped(name: &str, body: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut out = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(&mut out);
    writer
        .start_file(name, zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(body).unwrap();
    writer.finish().unwrap();
    out.into_inner()
}

#[tokio::test]
async fn reads_one_capped_file_from_an_artifact() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/app/actions/artifacts/5/zip"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(zipped("stackspan-evidence.json", br#"{"schema":1}"#)),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo/app/actions/artifacts/6/zip"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(zipped("stackspan-evidence.json", &vec![b' '; 5000])),
        )
        .mount(&server)
        .await;

    let github = client(&server);
    let token = github.actions_token(&config(), 42, 7).await.unwrap();
    let file = github
        .artifact_file(&token, "octo/app", 5, "stackspan-evidence.json", 4096)
        .await
        .unwrap();
    assert_eq!(file, br#"{"schema":1}"#);
    assert!(
        github
            .artifact_file(&token, "octo/app", 5, "other.json", 4096)
            .await
            .is_err()
    );
    // Compresses below the cap, but unpacks past it.
    assert!(
        github
            .artifact_file(&token, "octo/app", 6, "stackspan-evidence.json", 4096)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn compares_two_commits_and_flags_rewritten_history() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/app/installations/42/access_tokens"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "token": "t" })))
        .mount(&server)
        .await;
    let (base, head) = ("a".repeat(40), "b".repeat(40));
    Mock::given(method("GET"))
        .and(path(format!("/repos/octo/app/compare/{base}...{head}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "status": "diverged", "files": files(0..3) })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let github = client(&server);
    let token = github.pull_request_token(&config(), 42, 7).await.unwrap();
    let compared = github
        .compare_files(&token, "octo/app", &base, &head, 2)
        .await
        .unwrap();
    assert!(compared.diverged);
    assert_eq!(compared.total_files, 3);
    assert_eq!(compared.files.len(), 2);
    assert_eq!(compared.files[0].filename, "src/f0.ts");

    // Anything but full SHAs never reaches GitHub.
    assert!(
        github
            .compare_files(&token, "octo/app", "main", &head, 2)
            .await
            .is_err()
    );
}
