use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use crate::app_auth::{InstallationToken, app_jwt};
use crate::{GitHubAppConfig, GitHubError, Installation, Repository, Secret};

const PER_PAGE: usize = 100;
/// The Actions variables endpoint returns at most 30 per page.
const VARIABLES_PER_PAGE: usize = 30;
/// Upper bound on pages fetched for one list, so a huge account can't stall a request.
const MAX_PAGES: usize = 10;
/// GitHub's largest page for pull request files.
const FILES_PER_PAGE: usize = 100;
/// Largest file `read_text_file` accepts.
const MAX_TEXT_FILE_BYTES: usize = 64 * 1024;

/// One GitHub Actions variable. Variables are plain configuration, not secrets.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RepositoryVariable {
    pub name: String,
    pub value: String,
}

/// A GitHub user access token. It is used once during the install callback
/// and never stored.
#[derive(Debug)]
pub struct UserToken(Secret);

/// A small GitHub REST client. Create one and share it; `reqwest::Client`
/// pools connections internally.
#[derive(Debug, Clone)]
pub struct GitHubClient {
    http: reqwest::Client,
    /// `https://api.github.com/`
    api_base: Url,
    /// `https://github.com/`, which hosts the OAuth endpoints.
    web_base: Url,
}

impl GitHubClient {
    pub fn new() -> Result<Self, GitHubError> {
        Self::with_base_urls(
            Url::parse("https://api.github.com/").expect("static URL is valid"),
            Url::parse("https://github.com/").expect("static URL is valid"),
        )
    }

    /// Point the client at another server. Tests use this to talk to a mock.
    /// Both URLs should end with `/`.
    pub fn with_base_urls(api_base: Url, web_base: Url) -> Result<Self, GitHubError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("stackspan-release-control"),
        );
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static("2022-11-28"),
        );
        let http = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        Ok(Self {
            http,
            api_base,
            web_base,
        })
    }

    /// Trades the one-time `code` from the callback for a user access token.
    pub async fn exchange_code(
        &self,
        config: &GitHubAppConfig,
        code: &str,
    ) -> Result<UserToken, GitHubError> {
        // GitHub answers with either a token or an error, both with status 200.
        // `untagged` makes serde try each shape in order.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum TokenResponse {
            Token { access_token: String },
            Error { error: String },
        }

        let url = self
            .web_base
            .join("login/oauth/access_token")
            .expect("valid path");
        let response = self
            .http
            .post(url)
            .header(ACCEPT, "application/json")
            .form(&[
                ("client_id", config.client_id.as_str()),
                ("client_secret", config.client_secret.expose()),
                ("code", code),
            ])
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: "login/oauth/access_token".into(),
            });
        }
        match response.json::<TokenResponse>().await? {
            TokenResponse::Token { access_token } => Ok(UserToken(Secret::new(access_token))),
            TokenResponse::Error { error } => Err(GitHubError::OAuth(error)),
        }
    }

    /// The app's installations this user can access.
    pub async fn user_installations(
        &self,
        token: &UserToken,
    ) -> Result<Vec<Installation>, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            installations: Vec<Installation>,
        }

        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let Page { installations } = self
                .get(&token.0, "user/installations", page, PER_PAGE)
                .await?;
            let count = installations.len();
            all.extend(installations);
            if count < PER_PAGE {
                break;
            }
        }
        Ok(all)
    }

    /// Finds `installation_id` among the installations this user can access.
    pub async fn find_user_installation(
        &self,
        token: &UserToken,
        installation_id: u64,
    ) -> Result<Installation, GitHubError> {
        self.user_installations(token)
            .await?
            .into_iter()
            .find(|i| i.id == installation_id)
            .ok_or(GitHubError::InstallationNotAccessible(installation_id))
    }

    /// Repositories the user can access through this installation.
    pub async fn installation_repositories(
        &self,
        token: &UserToken,
        installation_id: u64,
    ) -> Result<Vec<Repository>, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            repositories: Vec<Repository>,
        }

        let path = format!("user/installations/{installation_id}/repositories");
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let Page { repositories } = self.get(&token.0, &path, page, PER_PAGE).await?;
            let count = repositories.len();
            all.extend(repositories);
            if count < PER_PAGE {
                break;
            }
        }
        Ok(all)
    }

    /// An installation token that can only read the contents of one repository.
    /// Narrowing it here means a bug elsewhere can't use it on another repository
    /// or for anything but reading.
    pub async fn repository_read_token(
        &self,
        config: &GitHubAppConfig,
        installation_id: u64,
        repository_id: u64,
    ) -> Result<InstallationToken, GitHubError> {
        let permissions = serde_json::json!({ "contents": "read" });
        self.repository_token(config, installation_id, repository_id, permissions)
            .await
    }

    /// An installation token that can only read one repository's Actions
    /// variables. GitHub refuses it (422) until the app has the Variables
    /// permission and the installation has accepted it.
    pub async fn repository_variables_token(
        &self,
        config: &GitHubAppConfig,
        installation_id: u64,
        repository_id: u64,
    ) -> Result<InstallationToken, GitHubError> {
        // GitHub names this permission `actions_variables` on installations
        // ("Read access to actions variables"). Older apps are asked with
        // `variables` if the first name is refused.
        let permissions = serde_json::json!({ "actions_variables": "read" });
        match self
            .repository_token(config, installation_id, repository_id, permissions)
            .await
        {
            Err(GitHubError::Api { status: 422, .. }) => {
                let permissions = serde_json::json!({ "variables": "read" });
                self.repository_token(config, installation_id, repository_id, permissions)
                    .await
            }
            other => other,
        }
    }

    /// An installation token that can only read one repository's pull
    /// requests. GitHub refuses it (422) until the app has that permission.
    pub async fn pull_request_token(
        &self,
        config: &GitHubAppConfig,
        installation_id: u64,
        repository_id: u64,
    ) -> Result<InstallationToken, GitHubError> {
        let permissions = serde_json::json!({ "pull_requests": "read" });
        self.repository_token(config, installation_id, repository_id, permissions)
            .await
    }

    /// The pull request's current head commit and its changed files, at most
    /// `limit` of them (GitHub itself stops at 3000). `changed_files` is
    /// GitHub's total, so a cut-off list can be reported as such.
    pub async fn pull_request_files(
        &self,
        token: &InstallationToken,
        full_name: &str,
        number: u64,
        limit: usize,
    ) -> Result<PullRequestFiles, GitHubError> {
        #[derive(Deserialize)]
        struct Pull {
            changed_files: u64,
            head: Head,
        }
        #[derive(Deserialize)]
        struct Head {
            sha: String,
        }

        let (owner, name) = split_full_name(full_name)?;
        let path = format!("repos/{owner}/{name}/pulls/{number}");
        let Pull {
            changed_files,
            head,
        } = self.get(&token.0, &path, 1, 1).await?;
        let files_path = format!("{path}/files");
        let mut files: Vec<PullRequestFile> = Vec::new();
        let wanted = limit.min(changed_files as usize);
        let mut page = 1;
        while files.len() < wanted {
            let batch: Vec<PullRequestFile> = self
                .get(&token.0, &files_path, page, FILES_PER_PAGE)
                .await?;
            let count = batch.len();
            files.extend(batch);
            if count < FILES_PER_PAGE {
                break;
            }
            page += 1;
        }
        files.truncate(limit);
        Ok(PullRequestFiles {
            head_sha: head.sha,
            changed_files,
            files,
        })
    }

    /// The pull request's current head commit and whether it's still open.
    pub async fn pull_request_head(
        &self,
        token: &InstallationToken,
        full_name: &str,
        number: u64,
    ) -> Result<PullRequestHead, GitHubError> {
        #[derive(Deserialize)]
        struct Pull {
            state: String,
            #[serde(default)]
            title: String,
            head: Head,
            #[serde(default)]
            base: Option<Base>,
        }
        #[derive(Deserialize)]
        struct Head {
            sha: String,
            #[serde(rename = "ref", default)]
            name: String,
        }
        #[derive(Deserialize)]
        struct Base {
            #[serde(rename = "ref")]
            name: String,
        }
        let (owner, name) = split_full_name(full_name)?;
        let Pull {
            state,
            title,
            head,
            base,
        } = self
            .get(
                &token.0,
                &format!("repos/{owner}/{name}/pulls/{number}"),
                1,
                1,
            )
            .await?;
        Ok(PullRequestHead {
            sha: head.sha.to_ascii_lowercase(),
            open: state == "open",
            title,
            head_ref: head.name,
            base_ref: base.map(|b| b.name).unwrap_or_default(),
        })
    }

    /// `login`'s role on the repository: `admin`, `maintain`, `write`,
    /// `triage`, `read`, or a custom role's name. A non-collaborator is a 404.
    pub async fn repository_role(
        &self,
        token: &InstallationToken,
        full_name: &str,
        login: &str,
    ) -> Result<String, GitHubError> {
        #[derive(Deserialize)]
        struct Permission {
            role_name: String,
        }
        let (owner, name) = split_full_name(full_name)?;
        let valid = (1..=39).contains(&login.len())
            && login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !valid {
            return Err(GitHubError::InvalidLogin(login.to_owned()));
        }
        let path = format!("repos/{owner}/{name}/collaborators/{login}/permission");
        let Permission { role_name } = self.get(&token.0, &path, 1, 1).await?;
        Ok(role_name)
    }

    /// The files changed from `base` to `head` (`GET …/compare/{base}...{head}`),
    /// at most `limit` (GitHub sends up to 300). Both must be full commit SHAs.
    pub async fn compare_files(
        &self,
        token: &InstallationToken,
        full_name: &str,
        base: &str,
        head: &str,
        limit: usize,
    ) -> Result<ComparedFiles, GitHubError> {
        #[derive(Deserialize)]
        struct Comparison {
            status: String,
            #[serde(default)]
            files: Vec<PullRequestFile>,
        }
        let (owner, name) = split_full_name(full_name)?;
        for sha in [base, head] {
            if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(GitHubError::InvalidCommit(sha.to_owned()));
            }
        }
        let path = format!("repos/{owner}/{name}/compare/{base}...{head}");
        // per_page pages the commit list; the files come with the first page.
        let Comparison { status, mut files } = self.get(&token.0, &path, 1, 1).await?;
        let total_files = files.len() as u64;
        files.truncate(limit);
        Ok(ComparedFiles {
            diverged: status == "diverged" || status == "behind",
            total_files,
            files,
        })
    }

    /// An installation token that can only run one repository's workflows.
    /// GitHub refuses it (422) until the app has Actions: Read and write.
    pub async fn actions_token(
        &self,
        config: &GitHubAppConfig,
        installation_id: u64,
        repository_id: u64,
    ) -> Result<InstallationToken, GitHubError> {
        let permissions = serde_json::json!({ "actions": "write" });
        self.repository_token(config, installation_id, repository_id, permissions)
            .await
    }

    /// An installation token that can only write one repository's checks.
    /// GitHub refuses it (422) until the app has that permission.
    pub async fn checks_token(
        &self,
        config: &GitHubAppConfig,
        installation_id: u64,
        repository_id: u64,
    ) -> Result<InstallationToken, GitHubError> {
        let permissions = serde_json::json!({ "checks": "write" });
        self.repository_token(config, installation_id, repository_id, permissions)
            .await
    }

    /// Creates a check run (`name`, `head_sha`, `status`, …) and returns its id.
    pub async fn create_check_run(
        &self,
        token: &InstallationToken,
        full_name: &str,
        body: &serde_json::Value,
    ) -> Result<u64, GitHubError> {
        #[derive(Deserialize)]
        struct Created {
            id: u64,
        }

        let (owner, name) = split_full_name(full_name)?;
        let path = format!("repos/{owner}/{name}/check-runs");
        let response = self
            .send_check(reqwest::Method::POST, token, path, body)
            .await?;
        Ok(response.json::<Created>().await?.id)
    }

    /// Changes a check run this app created.
    pub async fn update_check_run(
        &self,
        token: &InstallationToken,
        full_name: &str,
        id: u64,
        body: &serde_json::Value,
    ) -> Result<(), GitHubError> {
        let (owner, name) = split_full_name(full_name)?;
        let path = format!("repos/{owner}/{name}/check-runs/{id}");
        self.send_check(reqwest::Method::PATCH, token, path, body)
            .await
            .map(|_| ())
    }

    async fn send_check(
        &self,
        method: reqwest::Method,
        token: &InstallationToken,
        path: String,
        body: &serde_json::Value,
    ) -> Result<reqwest::Response, GitHubError> {
        let url = self.api_base.join(&path).expect("valid path");
        let response = self
            .http
            .request(method, url)
            .bearer_auth(token.0.expose())
            .json(body)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: path,
            });
        }
        Ok(response)
    }

    /// Starts `workflow` (a file in `.github/workflows`) on `git_ref` with
    /// `inputs`. Returns the new workflow run when GitHub reports it.
    pub async fn dispatch_workflow(
        &self,
        token: &InstallationToken,
        full_name: &str,
        workflow: &str,
        git_ref: &str,
        inputs: &std::collections::BTreeMap<&str, String>,
    ) -> Result<Option<DispatchedRun>, GitHubError> {
        let (owner, name) = split_full_name(full_name)?;
        check_workflow_and_ref(workflow, git_ref)?;
        let path = format!("repos/{owner}/{name}/actions/workflows/{workflow}/dispatches");
        let url = self.api_base.join(&path).expect("valid path");
        let response = self
            .http
            .post(url)
            .bearer_auth(token.0.expose())
            .json(&serde_json::json!({ "ref": git_ref, "inputs": inputs, "return_run_details": true }))
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: path,
            });
        }
        if status.as_u16() == 204 {
            return Ok(None);
        }
        Ok(response.json::<DispatchedRun>().await.ok())
    }

    /// The newest `workflow_dispatch` runs of one workflow file on one branch
    /// (at most 100), with their titles: a dispatch that died before saving
    /// what it started finds those runs again by title. Needs Actions: read.
    pub async fn dispatched_runs(
        &self,
        token: &InstallationToken,
        full_name: &str,
        workflow: &str,
        branch: &str,
    ) -> Result<Vec<ListedRun>, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            workflow_runs: Vec<ListedRun>,
        }

        let (owner, name) = split_full_name(full_name)?;
        check_workflow_and_ref(workflow, branch)?;
        let path = format!("repos/{owner}/{name}/actions/workflows/{workflow}/runs");
        let mut url = self.api_base.join(&path).expect("valid path");
        url.query_pairs_mut()
            .append_pair("event", "workflow_dispatch")
            .append_pair("branch", branch)
            .append_pair("per_page", "100");
        let response = self
            .http
            .get(url)
            .bearer_auth(token.0.expose())
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: path,
            });
        }
        Ok(response.json::<Page>().await?.workflow_runs)
    }

    /// One workflow run (FR-08). Needs Actions: read.
    pub async fn workflow_run(
        &self,
        token: &InstallationToken,
        full_name: &str,
        run_id: u64,
    ) -> Result<WorkflowRun, GitHubError> {
        let (owner, name) = split_full_name(full_name)?;
        self.get(
            &token.0,
            &format!("repos/{owner}/{name}/actions/runs/{run_id}"),
            1,
            1,
        )
        .await
    }

    /// A workflow run's artifacts: names, ids and the digests GitHub computed.
    /// The first 100 are plenty for Stackspan's workflows, which upload two.
    pub async fn workflow_run_artifacts(
        &self,
        token: &InstallationToken,
        full_name: &str,
        run_id: u64,
    ) -> Result<Vec<WorkflowArtifact>, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            artifacts: Vec<WorkflowArtifact>,
        }
        let (owner, name) = split_full_name(full_name)?;
        let page: Page = self
            .get(
                &token.0,
                &format!("repos/{owner}/{name}/actions/runs/{run_id}/artifacts"),
                1,
                100,
            )
            .await?;
        Ok(page.artifacts)
    }

    /// The first step that failed in a workflow run's failed job, as GitHub
    /// names it. `None` when a job failed with no failed step (the runner
    /// went away) or no job failed.
    pub async fn failed_step(
        &self,
        token: &InstallationToken,
        full_name: &str,
        run_id: u64,
    ) -> Result<Option<String>, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            jobs: Vec<RunJob>,
        }
        #[derive(Deserialize)]
        struct RunJob {
            conclusion: Option<String>,
            #[serde(default)]
            steps: Vec<Step>,
        }
        #[derive(Deserialize)]
        struct Step {
            name: String,
            conclusion: Option<String>,
            number: u32,
        }
        let (owner, name) = split_full_name(full_name)?;
        let page: Page = self
            .get(
                &token.0,
                &format!("repos/{owner}/{name}/actions/runs/{run_id}/jobs"),
                1,
                100,
            )
            .await?;
        let failed = |c: &Option<String>| {
            matches!(c.as_deref(), Some("failure" | "timed_out" | "cancelled"))
        };
        Ok(page
            .jobs
            .into_iter()
            .filter(|job| failed(&job.conclusion))
            .find_map(|job| {
                job.steps
                    .into_iter()
                    .filter(|step| failed(&step.conclusion))
                    .min_by_key(|step| step.number)
                    .map(|step| step.name)
            }))
    }

    /// One small file from a workflow run's artifact: GitHub serves
    /// artifacts as zip files (by redirect to storage; reqwest drops the
    /// token when the redirect leaves GitHub's host). The artifact and the
    /// file are both capped at `max_bytes`; anything bigger is refused.
    pub async fn artifact_file(
        &self,
        token: &InstallationToken,
        full_name: &str,
        artifact_id: u64,
        file_name: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, GitHubError> {
        use std::io::Read;
        let (owner, name) = split_full_name(full_name)?;
        let path = format!("repos/{owner}/{name}/actions/artifacts/{artifact_id}/zip");
        let url = self.api_base.join(&path).expect("valid path");
        let mut response = self
            .http
            .get(url)
            .bearer_auth(token.0.expose())
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: path,
            });
        }
        let too_big = || GitHubError::Api {
            status: 413,
            endpoint: path.clone(),
        };
        let mut zipped = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if zipped.len() + chunk.len() > max_bytes {
                return Err(too_big());
            }
            zipped.extend_from_slice(&chunk);
        }
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(zipped)).map_err(|_| too_big())?;
        let file = archive.by_name(file_name).map_err(|_| GitHubError::Api {
            status: 404,
            endpoint: format!("{path}#{file_name}"),
        })?;
        let mut contents = Vec::new();
        // Read one byte past the cap to tell "exactly max" from "too big".
        file.take(max_bytes as u64 + 1)
            .read_to_end(&mut contents)
            .map_err(|_| too_big())?;
        if contents.len() > max_bytes {
            return Err(too_big());
        }
        Ok(contents)
    }

    /// The app's installation on `full_name`, found as the app itself, so a
    /// reinstall (which changes the id) needs no configuration change. A 404
    /// means the app isn't installed there.
    pub async fn repository_installation(
        &self,
        config: &GitHubAppConfig,
        full_name: &str,
    ) -> Result<u64, GitHubError> {
        #[derive(Deserialize)]
        struct Installation {
            id: u64,
        }
        let (owner, name) = split_full_name(full_name)?;
        let path = format!("repos/{owner}/{name}/installation");
        let jwt = app_jwt(config)?;
        let url = self.api_base.join(&path).expect("valid path");
        let response = self.http.get(url).bearer_auth(jwt.expose()).send().await?;
        if !response.status().is_success() {
            return Err(GitHubError::Api {
                status: response.status().as_u16(),
                endpoint: path,
            });
        }
        let Installation { id } = response.json().await?;
        Ok(id)
    }

    async fn repository_token(
        &self,
        config: &GitHubAppConfig,
        installation_id: u64,
        repository_id: u64,
        permissions: serde_json::Value,
    ) -> Result<InstallationToken, GitHubError> {
        #[derive(Deserialize)]
        struct TokenResponse {
            token: String,
        }

        let jwt = app_jwt(config)?;
        let path = format!("app/installations/{installation_id}/access_tokens");
        let url = self.api_base.join(&path).expect("valid path");
        let response = self
            .http
            .post(url)
            .bearer_auth(jwt.expose())
            .json(&serde_json::json!({
                "repository_ids": [repository_id],
                "permissions": permissions,
            }))
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            // GitHub's own reason (e.g. which permission it refused) is not
            // secret and is the only way to tell refusals apart.
            #[derive(Deserialize)]
            struct Refusal {
                message: Option<String>,
            }
            let reason = response
                .json::<Refusal>()
                .await
                .ok()
                .and_then(|r| r.message)
                .unwrap_or_default();
            eprintln!(
                "GitHub refused an installation token ({status}) for {permissions}: {reason}"
            );
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: path,
            });
        }
        let TokenResponse { token } = response.json().await?;
        Ok(InstallationToken(Secret::new(token)))
    }

    /// The repository's GitHub Actions variables (not secrets), by name.
    pub async fn repository_variables(
        &self,
        token: &InstallationToken,
        full_name: &str,
    ) -> Result<Vec<RepositoryVariable>, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            variables: Vec<RepositoryVariable>,
        }

        let (owner, name) = split_full_name(full_name)?;
        let path = format!("repos/{owner}/{name}/actions/variables");
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let Page { variables } = self.get(&token.0, &path, page, VARIABLES_PER_PAGE).await?;
            let count = variables.len();
            all.extend(variables);
            if count < VARIABLES_PER_PAGE {
                break;
            }
        }
        Ok(all)
    }

    /// Whether `path` is a file on `git_ref` (a branch name) of `full_name`.
    pub async fn file_exists(
        &self,
        token: &InstallationToken,
        full_name: &str,
        path: &str,
        git_ref: &str,
    ) -> Result<bool, GitHubError> {
        let url = self.contents_url(full_name, path, git_ref)?;
        let response = self
            .http
            .get(url)
            .bearer_auth(token.0.expose())
            .send()
            .await?;
        match response.status().as_u16() {
            // A directory comes back as a JSON array, a file as an object.
            200 => {
                let body: serde_json::Value = response.json().await?;
                Ok(body.get("type").and_then(|t| t.as_str()) == Some("file"))
            }
            404 => Ok(false),
            status => Err(GitHubError::Api {
                status,
                endpoint: format!("repos/{full_name}/contents/{path}"),
            }),
        }
    }

    /// A text file's contents, or `None` if it doesn't exist. Files larger
    /// than `MAX_TEXT_FILE_BYTES` are refused: a policy file is a few hundred
    /// bytes, and anything far bigger is not one.
    pub async fn read_text_file(
        &self,
        token: &InstallationToken,
        full_name: &str,
        path: &str,
        git_ref: &str,
    ) -> Result<Option<String>, GitHubError> {
        let url = self.contents_url(full_name, path, git_ref)?;
        let endpoint = || format!("repos/{full_name}/contents/{path}");
        let response = self
            .http
            .get(url)
            .bearer_auth(token.0.expose())
            // Ask for the raw file instead of base64 inside JSON.
            .header(ACCEPT, "application/vnd.github.raw+json")
            .send()
            .await?;
        match response.status().as_u16() {
            200 => {
                let bytes = response.bytes().await?;
                if bytes.len() > MAX_TEXT_FILE_BYTES {
                    return Err(GitHubError::FileTooLarge(endpoint()));
                }
                String::from_utf8(bytes.to_vec())
                    .map(Some)
                    .map_err(|_| GitHubError::NotText(endpoint()))
            }
            404 => Ok(None),
            status => Err(GitHubError::Api {
                status,
                endpoint: endpoint(),
            }),
        }
    }

    /// The signed-in user's login, recorded as the author of saved policies.
    pub async fn user_login(&self, token: &UserToken) -> Result<String, GitHubError> {
        #[derive(Deserialize)]
        struct User {
            login: String,
        }

        let url = self.api_base.join("user").expect("valid path");
        let response = self
            .http
            .get(url)
            .bearer_auth(token.0.expose())
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: "user".into(),
            });
        }
        let User { login } = response.json().await?;
        Ok(login)
    }

    /// `repos/{owner}/{name}/contents/{path}?ref={git_ref}`, with every
    /// segment escaped so a path can't escape the repository.
    fn contents_url(&self, full_name: &str, path: &str, git_ref: &str) -> Result<Url, GitHubError> {
        let (owner, name) = full_name
            .split_once('/')
            .ok_or_else(|| GitHubError::InvalidRepositoryName(full_name.to_owned()))?;
        let mut url = self.api_base.clone();
        url.path_segments_mut()
            .expect("the API base URL has a path")
            .pop_if_empty()
            .extend(["repos", owner, name, "contents"])
            .extend(path.split('/'));
        url.query_pairs_mut().append_pair("ref", git_ref);
        Ok(url)
    }

    /// One authenticated GET of a paginated list endpoint. Generic over the
    /// response type `T`, which the caller picks.
    async fn get<T: DeserializeOwned>(
        &self,
        token: &Secret,
        path: &str,
        page: usize,
        per_page: usize,
    ) -> Result<T, GitHubError> {
        let mut url = self.api_base.join(path).expect("valid path");
        url.query_pairs_mut()
            .append_pair("per_page", &per_page.to_string())
            .append_pair("page", &page.to_string());
        let response = self
            .http
            .get(url)
            .bearer_auth(token.expose())
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(GitHubError::Api {
                status: status.as_u16(),
                endpoint: path.to_owned(),
            });
        }
        Ok(response.json().await?)
    }
}

/// A workflow file name and a branch that can't change the request path.
fn check_workflow_and_ref(workflow: &str, git_ref: &str) -> Result<(), GitHubError> {
    let file_ok = workflow.ends_with(".yml")
        && workflow.len() <= 64
        && workflow
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    let ref_ok = !git_ref.is_empty()
        && !git_ref.contains("..")
        && git_ref
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'));
    if file_ok && ref_ok {
        Ok(())
    } else {
        Err(GitHubError::InvalidRepositoryName(format!(
            "{workflow}@{git_ref}"
        )))
    }
}

/// `owner/name`, refusing anything that could change the request path.
fn split_full_name(full_name: &str) -> Result<(&str, &str), GitHubError> {
    let (owner, name) = full_name
        .split_once('/')
        .ok_or_else(|| GitHubError::InvalidRepositoryName(full_name.to_owned()))?;
    if [owner, name]
        .iter()
        .any(|part| part.is_empty() || part.contains(['/', '?', '#', '%']) || *part == "..")
    {
        return Err(GitHubError::InvalidRepositoryName(full_name.to_owned()));
    }
    Ok((owner, name))
}

/// One entry of `GET /repos/{o}/{n}/pulls/{number}/files`, without the patch.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PullRequestFile {
    pub filename: String,
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
    pub previous_filename: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PullRequestFiles {
    /// The pull request's head commit when the list was read.
    pub head_sha: String,
    pub changed_files: u64,
    pub files: Vec<PullRequestFile>,
}

/// A pull request's head as GitHub has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestHead {
    pub sha: String,
    pub open: bool,
    pub title: String,
    /// The pull request's branch.
    pub head_ref: String,
    /// The branch it would merge into.
    pub base_ref: String,
}

/// The files between two commits.
#[derive(Debug, Clone, PartialEq)]
pub struct ComparedFiles {
    /// `head` doesn't descend from `base` (history was rewritten), so GitHub
    /// compared from their common ancestor.
    pub diverged: bool,
    /// Files GitHub reported, at most 300 (it lists no more).
    pub total_files: u64,
    pub files: Vec<PullRequestFile>,
}

/// `GET /repos/{owner}/{repo}/actions/runs/{id}`, the fields Stackspan judges.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct WorkflowRun {
    pub id: u64,
    pub event: String,
    pub path: String,
    pub head_branch: Option<String>,
    pub head_sha: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    #[serde(default = "first_attempt")]
    pub run_attempt: u32,
    pub html_url: String,
    pub repository: RunRepository,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RunRepository {
    pub id: u64,
}

fn first_attempt() -> u32 {
    1
}

/// One artifact of a workflow run.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct WorkflowArtifact {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub size_in_bytes: u64,
    #[serde(default)]
    pub expired: bool,
}

/// One entry of a workflow's run list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ListedRun {
    pub id: u64,
    pub html_url: String,
    /// The run's `run-name`, which Stackspan's workflows set to
    /// `… <stackspan run>/<node> #<attempt>`.
    #[serde(default)]
    pub display_title: String,
}

/// GitHub's answer to a dispatch with `return_run_details`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DispatchedRun {
    pub workflow_run_id: u64,
    pub html_url: String,
}
