use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use crate::{GitHubAppConfig, GitHubError, Installation, Repository, Secret};

const PER_PAGE: usize = 100;
/// Upper bound on pages fetched for one list, so a huge account can't stall a request.
const MAX_PAGES: usize = 10;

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
        headers.insert(USER_AGENT, HeaderValue::from_static("intent-release-control"));
        headers.insert(ACCEPT, HeaderValue::from_static("application/vnd.github+json"));
        headers.insert("X-GitHub-Api-Version", HeaderValue::from_static("2022-11-28"));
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

        let url = self.web_base.join("login/oauth/access_token").expect("valid path");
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

    /// Finds `installation_id` among the installations this user can access.
    pub async fn find_user_installation(
        &self,
        token: &UserToken,
        installation_id: u64,
    ) -> Result<Installation, GitHubError> {
        #[derive(Deserialize)]
        struct Page {
            installations: Vec<Installation>,
        }

        for page in 1..=MAX_PAGES {
            let Page { installations } = self
                .get(token, "user/installations", page)
                .await?;
            let count = installations.len();
            if let Some(found) = installations.into_iter().find(|i| i.id == installation_id) {
                return Ok(found);
            }
            if count < PER_PAGE {
                break;
            }
        }
        Err(GitHubError::InstallationNotAccessible(installation_id))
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
            let Page { repositories } = self.get(token, &path, page).await?;
            let count = repositories.len();
            all.extend(repositories);
            if count < PER_PAGE {
                break;
            }
        }
        Ok(all)
    }

    /// One authenticated GET of a paginated list endpoint. Generic over the
    /// response type `T`, which the caller picks.
    async fn get<T: DeserializeOwned>(
        &self,
        token: &UserToken,
        path: &str,
        page: usize,
    ) -> Result<T, GitHubError> {
        let mut url = self.api_base.join(path).expect("valid path");
        url.query_pairs_mut()
            .append_pair("per_page", &PER_PAGE.to_string())
            .append_pair("page", &page.to_string());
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
                endpoint: path.to_owned(),
            });
        }
        Ok(response.json().await?)
    }
}
