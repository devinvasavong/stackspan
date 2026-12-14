//! Step 2 of onboarding: check the repository for Stackspan's workflow templates.
//! `stackspan-core` decides what is required; `stackspan-github` fetches the files.

use std::collections::HashSet;

use serde::Serialize;
use stackspan_core::onboarding::{REQUIRED_TEMPLATES, TemplateReport};
use stackspan_core::release_policy::{PolicyDocument, PolicyIssue};
use stackspan_github::GitHubError;

use stackspan_core::preview_target::{PreviewTarget, VariableStatus, compare_variables};

use crate::GitHub;
use crate::session::OnboardingSession;

/// The outcome of a check, as sent to the browser.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TemplateCheck {
    Checked(TemplateReport),
    /// The check itself could not run. `ready` is never true here.
    Unavailable {
        message: &'static str,
    },
}

pub async fn check_templates(github: &GitHub, session: &OnboardingSession) -> TemplateCheck {
    match fetch_report(github, session).await {
        Ok(report) => TemplateCheck::Checked(report),
        Err(error) => {
            eprintln!("template check failed for {}: {error}", session.repository);
            TemplateCheck::Unavailable {
                message: explain(&error),
            }
        }
    }
}

async fn fetch_report(
    github: &GitHub,
    session: &OnboardingSession,
) -> Result<TemplateReport, GitHubError> {
    let token = github
        .client
        .repository_read_token(
            &github.config,
            session.installation_id,
            session.repository_id,
        )
        .await?;

    // Three small requests, one after another. `?` stops at the first error, so
    // a failed lookup can never be mistaken for a missing file.
    let mut present = HashSet::new();
    for template in REQUIRED_TEMPLATES {
        let exists = github
            .client
            .file_exists(
                &token,
                &session.repository,
                template.path,
                &session.default_branch,
            )
            .await?;
        if exists {
            present.insert(template.path);
        }
    }
    Ok(TemplateReport::build(
        session.default_branch.clone(),
        |path| present.contains(path),
    ))
}

fn explain(error: &GitHubError) -> &'static str {
    match error {
        // GitHub refuses the token when the app lacks the permission it asks for.
        GitHubError::Api {
            status: 403 | 422,
            endpoint,
        } if endpoint.starts_with("app/installations") => {
            "The GitHub App can't read repository contents. In the app's settings, set Contents to Read-only, then accept the new permission on the installation."
        }
        // The installation in the session no longer exists: the app was
        // uninstalled or reinstalled since the session started.
        GitHubError::Api {
            status: 404,
            endpoint,
        } if endpoint.starts_with("app/installations") => {
            "The GitHub App is no longer installed on this repository. Connect the repository again."
        }
        GitHubError::Api { status: 401, .. } => {
            "GitHub rejected the app's credentials. Check GITHUB_CLIENT_ID and the private key."
        }
        _ => "GitHub could not be reached. Try again.",
    }
}

/// What the repository's own `stackspan.policy.yml` says, offered as the starting
/// point when Stackspan has no saved policy for it yet.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RepositoryPolicyFile {
    /// Parsed. `issues` lists what must change before it can be saved.
    Found {
        policy: PolicyDocument,
        issues: Vec<PolicyIssue>,
    },
    Missing,
    /// The file exists but isn't a policy document.
    Invalid {
        message: String,
    },
    Unavailable {
        message: &'static str,
    },
}

pub const POLICY_FILE: &str = "stackspan.policy.yml";

pub async fn read_repository_policy(
    github: &GitHub,
    session: &OnboardingSession,
) -> RepositoryPolicyFile {
    let text = async {
        let token = github
            .client
            .repository_read_token(
                &github.config,
                session.installation_id,
                session.repository_id,
            )
            .await?;
        github
            .client
            .read_text_file(
                &token,
                &session.repository,
                POLICY_FILE,
                &session.default_branch,
            )
            .await
    }
    .await;

    match text {
        Ok(None) => RepositoryPolicyFile::Missing,
        Ok(Some(text)) => match PolicyDocument::from_yaml(&text) {
            Ok(policy) => {
                let issues = policy.clone().validate().issues;
                RepositoryPolicyFile::Found { policy, issues }
            }
            Err(message) => RepositoryPolicyFile::Invalid { message },
        },
        Err(error) => {
            eprintln!(
                "reading {POLICY_FILE} failed for {}: {error}",
                session.repository
            );
            RepositoryPolicyFile::Unavailable {
                message: explain(&error),
            }
        }
    }
}

/// Step 4: whether the repository's Actions variables match the preview target,
/// as sent to the browser.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum VariablesCheck {
    /// `ready` is true when every variable matches.
    Checked {
        ready: bool,
        variables: Vec<VariableStatus>,
    },
    /// The app can't read variables yet: it needs the Variables permission.
    MissingPermission {
        message: &'static str,
    },
    Unavailable {
        message: &'static str,
    },
}

pub async fn check_variables(
    github: &GitHub,
    session: &OnboardingSession,
    target: &PreviewTarget,
) -> VariablesCheck {
    check_repository_variables(
        github,
        session.installation_id,
        session.repository_id,
        &session.repository,
        target,
    )
    .await
}

/// The same check without a browser session, for the dispatcher.
pub async fn check_repository_variables(
    github: &GitHub,
    installation_id: u64,
    repository_id: u64,
    repository: &str,
    target: &PreviewTarget,
) -> VariablesCheck {
    let actual = async {
        let token = github
            .client
            .repository_variables_token(&github.config, installation_id, repository_id)
            .await?;
        github.client.repository_variables(&token, repository).await
    }
    .await;
    match actual {
        Ok(actual) => {
            let pairs: Vec<(String, String)> =
                actual.into_iter().map(|v| (v.name, v.value)).collect();
            let variables = compare_variables(target, &pairs);
            VariablesCheck::Checked {
                ready: variables.iter().all(|v| v.matches),
                variables,
            }
        }
        // 422 on the token: the permission isn't granted to the installation.
        // 403 on the list: the token exists but can't read variables.
        Err(GitHubError::Api {
            status: 403 | 422, ..
        }) => VariablesCheck::MissingPermission {
            message: "The GitHub App can't read repository variables yet. In the app's settings, under Permissions → Repository, set Variables to Read-only, then accept the new permission on the installation.",
        },
        Err(error) => {
            eprintln!("variables check failed for {repository}: {error}");
            VariablesCheck::Unavailable {
                message: explain(&error),
            }
        }
    }
}
