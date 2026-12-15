//! GitHub App integration for Stackspan (PRD §6.1, FR-01).
//!
//! This crate only talks to GitHub. It knows nothing about HTTP servers,
//! cookies or AWS, so it can be tested on its own and reused by any service.
//!
//! The install flow:
//! 1. [`InstallState::generate`] makes a one-time CSRF token.
//! 2. [`install_url`] sends the user to GitHub to pick a repository and install the app.
//! 3. GitHub redirects back with a [`SetupCallback`].
//! 4. [`verify_installation`] proves the signed-in GitHub user can access that
//!    installation and lists its repositories.
//! 5. [`RepositoryScope::from_repositories`] checks Stackspan got exactly one repository.

mod app_auth;
mod client;
mod config;
mod error;
mod install;
mod scope;
mod state;

pub use app_auth::InstallationToken;
pub use client::{
    ComparedFiles, DispatchedRun, GitHubClient, ListedRun, PullRequestFile, PullRequestFiles,
    PullRequestHead, RepositoryVariable, RunRepository, UserToken, WorkflowArtifact, WorkflowRun,
};
pub use config::{AppPrivateKey, GitHubAppConfig, Secret};
pub use error::GitHubError;
pub use install::{SetupAction, SetupCallback, install_url};
pub use scope::RepositoryScope;
pub use state::InstallState;

use serde::{Deserialize, Serialize};

/// A GitHub App installation, as returned by `GET /user/installations`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    pub id: u64,
    pub account: Account,
    pub repository_selection: RepositorySelection,
    /// Where the user can change which repositories the app can see.
    pub html_url: String,
}

/// The user or organization the app is installed on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub login: String,
    /// `type` is a Rust keyword, so the field is renamed.
    #[serde(rename = "type")]
    pub kind: String,
}

/// Whether the installation covers every repository or a chosen list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositorySelection {
    All,
    Selected,
}

/// A repository the installation can access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub id: u64,
    pub full_name: String,
    pub private: bool,
    pub default_branch: String,
    pub html_url: String,
}

/// The result of a verified install: what was installed and what it can see.
#[derive(Debug, Clone, Serialize)]
pub struct VerifiedInstallation {
    /// The GitHub login of the person who installed the app.
    pub user: String,
    pub installation: Installation,
    pub scope: RepositoryScope,
}

/// Steps 4 and 5 of the flow, run when GitHub redirects back after an install.
///
/// The `installation_id` in the redirect URL is user-controlled, so it is never
/// trusted on its own: it must appear in the installations the user's own token
/// can see.
pub async fn verify_installation(
    client: &GitHubClient,
    config: &GitHubAppConfig,
    code: &str,
    installation_id: u64,
) -> Result<VerifiedInstallation, GitHubError> {
    let token = client.exchange_code(config, code).await?;
    let user = client.user_login(&token).await?;
    let installation = client
        .find_user_installation(&token, installation_id)
        .await?;
    let repositories = client
        .installation_repositories(&token, installation_id)
        .await?;
    let scope = RepositoryScope::from_repositories(&installation, repositories);
    Ok(VerifiedInstallation {
        user,
        installation,
        scope,
    })
}
