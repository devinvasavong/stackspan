//! Step 2 of onboarding: check the repository for Intent's workflow templates.
//! `intent-core` decides what is required; `intent-github` fetches the files.

use std::collections::HashSet;

use intent_core::onboarding::{REQUIRED_TEMPLATES, TemplateReport};
use intent_github::GitHubError;
use serde::Serialize;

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
        GitHubError::Api { status: 401, .. } => {
            "GitHub rejected the app's credentials. Check GITHUB_CLIENT_ID and the private key."
        }
        _ => "GitHub could not be reached. Try again.",
    }
}
