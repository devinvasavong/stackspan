//! GitHub App integration for Stackspan (PRD §6.1, FR-01).
//!
//! This crate only talks to GitHub. It knows nothing about HTTP servers,
//! cookies or AWS, so it can be tested on its own and reused by any service.
//!
//! The install flow:
//! 1. [`InstallState::generate`] makes a one-time CSRF token.
//! 2. [`install_url`] sends the user to GitHub to pick a repository and install the app.
//! 3. GitHub redirects back with a [`SetupCallback`].
//! 4. [`user_access`] proves the signed-in GitHub user can access that
//!    installation, and lists the repositories they can reach through the app.
//! 5. [`RepositoryScope::from_repositories`] checks repositories were chosen one by
//!    one, never "All repositories".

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
pub use install::{SetupAction, SetupCallback, install_url, sign_in_url};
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

/// What a signed-in user can reach through the app, as GitHub reports it.
#[derive(Debug, Clone)]
pub struct UserAccess {
    /// The user's GitHub login.
    pub user: String,
    /// One per account the app is installed on. The install the user just came
    /// from, if any, is first.
    pub installations: Vec<(Installation, RepositoryScope)>,
}

impl UserAccess {
    /// Every repository chosen for the app, with its installation's id.
    pub fn repositories(&self) -> impl Iterator<Item = (u64, &Repository)> {
        self.installations
            .iter()
            .flat_map(|(installation, scope)| match scope {
                RepositoryScope::Selected { repositories } => repositories
                    .iter()
                    .map(|r| (installation.id, r))
                    .collect::<Vec<_>>(),
                RepositoryScope::AllRepositories | RepositoryScope::Empty => Vec::new(),
            })
    }
}

/// Step 4 of the flow, run when GitHub redirects back after an install or a
/// sign-in.
///
/// `installed` is the `installation_id` in the redirect URL. It is
/// user-controlled, so it is never trusted on its own: it must appear in the
/// installations the user's own token can see.
///
/// An installation whose repositories can't be listed (suspended, or behind an
/// organization's single sign-on) is left out, so one account can't lock the
/// user out of the others. It is an error only for `installed`, or when no
/// other installation could be read.
pub async fn user_access(
    client: &GitHubClient,
    config: &GitHubAppConfig,
    code: &str,
    installed: Option<u64>,
) -> Result<UserAccess, GitHubError> {
    let token = client.exchange_code(config, code).await?;
    let user = client.user_login(&token).await?;
    let mut found = client.user_installations(&token).await?;
    if let Some(id) = installed {
        let position = found
            .iter()
            .position(|i| i.id == id)
            .ok_or(GitHubError::InstallationNotAccessible(id))?;
        found[..=position].rotate_right(1);
    }

    let mut installations = Vec::new();
    let mut skipped = None;
    for installation in found {
        match client
            .installation_repositories(&token, installation.id)
            .await
        {
            Ok(repositories) => {
                let scope = RepositoryScope::from_repositories(&installation, repositories);
                installations.push((installation, scope));
            }
            Err(error) if installed == Some(installation.id) => return Err(error),
            Err(error) => {
                eprintln!("installation {} was left out: {error}", installation.id);
                skipped = Some(error);
            }
        }
    }
    match skipped {
        Some(error) if installations.is_empty() => Err(error),
        _ => Ok(UserAccess {
            user,
            installations,
        }),
    }
}
