//! A maintainer's decision on a run (PRD FR-13) and the release-ready
//! manifest it produces (FR-14).
//!
//! An approval only lands when everything it rests on is still true at that
//! moment:
//! - the person is a maintainer on GitHub, checked live;
//! - the pull request is open and its head is the run's commit;
//! - the run is the one they looked at (same commit and plan revision);
//! - the release gate, evaluated again inside the save, is satisfied.
//!
//! Approving deploys nothing. The manifest records what was checked and who
//! approved it.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use stackspan_core::release::{Manifest, binding};
use stackspan_github::GitHubError;

use crate::AppState;
use crate::collector::{gate, planned_policy};
use crate::dispatcher::now;
use crate::session::OnboardingSession;
use crate::store::{Decision, RunState, StoreError, StoredRun, Transition};

/// Longest note kept with a decision.
pub const NOTE_LIMIT: usize = 500;

/// GitHub roles that count as the policy's `maintainer`.
const MAINTAINER_ROLES: &[&str] = &["admin", "maintain"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionRequest {
    pub approve: bool,
    /// The commit and plan revision the person was looking at.
    pub head_sha: String,
    pub plan_revision: u32,
    #[serde(default)]
    pub note: Option<String>,
}

/// Why a decision wasn't saved. Each maps to one response.
#[derive(Debug)]
pub enum Refusal {
    NotFound,
    /// The run isn't waiting for a decision; the message says what it is.
    NotDecidable(String),
    /// The run, or the pull request, changed since the person looked.
    Changed(String),
    NotMaintainer(String),
    /// The gate isn't satisfied; its blockers.
    Blocked(Vec<String>),
    Invalid(String),
    GitHub(String),
    Storage,
}

impl From<StoreError> for Refusal {
    fn from(_: StoreError) -> Self {
        Self::Storage
    }
}

/// Records `request` on the run, or says why not.
pub async fn decide(
    state: &AppState,
    session: &OnboardingSession,
    repository_id: u64,
    run_id: &str,
    request: DecisionRequest,
) -> Result<StoredRun, Refusal> {
    let note = request
        .note
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    if note
        .as_ref()
        .is_some_and(|n| n.chars().count() > NOTE_LIMIT)
    {
        return Err(Refusal::Invalid(format!(
            "Keep the note under {NOTE_LIMIT} characters."
        )));
    }
    let run = state
        .store
        .run(repository_id, run_id)
        .await?
        .ok_or(Refusal::NotFound)?;
    let allowed = allowed_states(request.approve);
    if !allowed.contains(&run.status) {
        return Err(Refusal::NotDecidable(not_decidable(&run)));
    }
    let revision = run.plan.as_ref().map_or(0, |p| p.revision);
    if !run.head_sha.eq_ignore_ascii_case(&request.head_sha) || revision != request.plan_revision {
        return Err(Refusal::Changed(
            "The run changed since you opened it. Review it again before deciding.".into(),
        ));
    }

    // Live checks against GitHub: who is deciding, and is this still the
    // pull request's code?
    let github = state.github.as_ref().ok_or_else(|| {
        Refusal::GitHub(
            "GitHub isn't configured on the API, so the approver can't be checked.".into(),
        )
    })?;
    let token = github
        .client
        .pull_request_token(&github.config, session.installation_id, repository_id)
        .await
        .map_err(|err| Refusal::GitHub(explain(&err)))?;
    let role = match github
        .client
        .repository_role(&token, &run.repository, &session.login)
        .await
    {
        Ok(role) => role,
        Err(GitHubError::Api { status: 404, .. }) => "none".into(),
        Err(err) => return Err(Refusal::GitHub(explain(&err))),
    };
    if !MAINTAINER_ROLES.contains(&role.as_str()) {
        return Err(Refusal::NotMaintainer(format!(
            "Only maintainers can approve or reject a release: the Maintain or Admin role on {}. {} has {}.",
            run.repository,
            session.login,
            if role == "none" {
                "no role there".to_owned()
            } else {
                format!("the {role} role")
            }
        )));
    }
    let head = github
        .client
        .pull_request_head(&token, &run.repository, run.number)
        .await
        .map_err(|err| Refusal::GitHub(explain(&err)))?;
    if !head.open {
        return Err(Refusal::Changed(
            "The pull request is closed, so there's nothing to release.".into(),
        ));
    }
    if !head.sha.eq_ignore_ascii_case(&run.head_sha) {
        return Err(Refusal::Changed(format!(
            "The pull request moved to {} since this run started. Decide on that commit's run instead.",
            &head.sha[..head.sha.len().min(7)]
        )));
    }

    let policy = planned_policy(state, &run).await?;
    if request.approve {
        let verdict = gate(&run, &policy);
        if !verdict.ready {
            return Err(Refusal::Blocked(verdict.all_blockers()));
        }
    }
    let preview_url = state
        .store
        .preview_target(repository_id)
        .await?
        .map(|stored| amplify_url(&stored.target.amplify_app_id, &stored.target.branch));

    let at = now();
    let login = session.login.clone();
    let saved = state
        .store
        .transition(repository_id, run_id, allowed, &|run| {
            // Everything again, against what is stored now.
            let revision = run.plan.as_ref().map_or(0, |p| p.revision);
            if !run.head_sha.eq_ignore_ascii_case(&request.head_sha)
                || revision != request.plan_revision
            {
                return;
            }
            let verdict = gate(run, &policy);
            if request.approve && !verdict.ready {
                return;
            }
            let bound = binding(&verdict, &run.head_sha, preview_url.clone());
            let (manifest, manifest_digest) = if request.approve {
                let manifest = Manifest {
                    schema: 1,
                    repository: run.repository.clone(),
                    pull_request: run.number,
                    base_ref: run.base_ref.clone(),
                    binding: bound.clone(),
                    checks: verdict.checks.clone(),
                    approved_by: login.clone(),
                    approved_at: at,
                    note: note.clone(),
                };
                let digest = manifest_digest(&manifest);
                (Some(manifest), Some(digest))
            } else {
                (None, None)
            };
            run.status = if request.approve {
                RunState::ReleaseReady
            } else {
                RunState::Rejected
            };
            run.gate = Some(verdict);
            run.decision = Some(Decision {
                approved: request.approve,
                by: login.clone(),
                at,
                note: note.clone(),
                binding: bound,
                manifest,
                manifest_digest,
                archive: None,
            });
        })
        .await?;
    match saved {
        Transition::Missing => Err(Refusal::NotFound),
        Transition::Changed(run)
            if run
                .decision
                .as_ref()
                .is_some_and(|d| d.at == at && d.by == session.login) =>
        {
            Ok(run)
        }
        Transition::Changed(run) | Transition::Unchanged(run) => Err(match run.gate {
            Some(gate) if request.approve && !gate.ready => Refusal::Blocked(gate.all_blockers()),
            _ => {
                Refusal::Changed("The run changed while you were deciding. Review it again.".into())
            }
        }),
    }
}

/// Statuses a decision may replace. Only an approval needs the gate
/// satisfied; a blocked run can still be rejected.
fn allowed_states(approve: bool) -> &'static [RunState] {
    if approve {
        &[RunState::AwaitingApproval, RunState::ChecksPassed]
    } else {
        &[
            RunState::AwaitingApproval,
            RunState::ChecksPassed,
            RunState::Blocked,
        ]
    }
}

fn not_decidable(run: &StoredRun) -> String {
    match run.status {
        RunState::ReleaseReady | RunState::Rejected => {
            "This run already has a decision. A new commit starts a new run.".into()
        }
        RunState::Superseded => {
            "A newer commit replaced this run. Decide on its run instead.".into()
        }
        RunState::ChecksFailed => {
            "A required check didn't pass, so this run can't be released.".into()
        }
        RunState::Blocked => {
            "The release gate is blocking this run, so it can only be rejected.".into()
        }
        _ => "The checks haven't finished yet.".into(),
    }
}

/// Stores an approved run's manifest in the evidence bucket (evidence.rs)
/// and records where. Best effort: the approval stands either way, and the
/// next manifest download tries again.
pub async fn archive_manifest(state: &AppState, repository_id: u64, run: StoredRun) -> StoredRun {
    let Some(evidence) = &state.evidence else {
        return run;
    };
    let Some(decision) = run.decision.as_ref().filter(|d| d.archive.is_none()) else {
        return run;
    };
    let (Some(manifest), Some(digest)) = (&decision.manifest, &decision.manifest_digest) else {
        return run;
    };
    let digest = digest.clone();
    let archive = match evidence
        .put_manifest(
            repository_id,
            &run.id,
            &digest,
            manifest_bytes(manifest),
            now(),
        )
        .await
    {
        Ok(archive) => archive,
        Err(message) => {
            eprintln!("run {}: manifest not archived: {message}", run.id);
            return run;
        }
    };
    let saved = state
        .store
        .transition(repository_id, &run.id, &[RunState::ReleaseReady], &|r| {
            if let Some(d) = r.decision.as_mut()
                && d.archive.is_none()
                && d.manifest_digest.as_deref() == Some(digest.as_str())
            {
                d.archive = Some(archive.clone());
            }
        })
        .await;
    match saved {
        Ok(Transition::Changed(r) | Transition::Unchanged(r)) => r,
        _ => run,
    }
}

/// The manifest as served, compact JSON, and its `sha256:` digest.
pub fn manifest_bytes(manifest: &Manifest) -> Vec<u8> {
    serde_json::to_vec(manifest).expect("a manifest always serializes")
}

fn manifest_digest(manifest: &Manifest) -> String {
    let hash = Sha256::digest(manifest_bytes(manifest));
    format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

/// Amplify's default domain for a branch (`/` becomes `-`).
fn amplify_url(app_id: &str, branch: &str) -> String {
    format!(
        "https://{}.{app_id}.amplifyapp.com",
        branch.replace('/', "-")
    )
}

fn explain(err: &GitHubError) -> String {
    match err {
        GitHubError::Api { status: 403 | 422, endpoint } if endpoint.contains("access_tokens") => {
            "The GitHub App can't read pull requests. In the app's settings, set Pull requests to Read-only, then accept the new permission on the installation.".into()
        }
        GitHubError::Api { status: 404, endpoint } if endpoint.contains("access_tokens") => {
            "The GitHub App installation no longer exists. Reconnect the repository.".into()
        }
        other => {
            eprintln!("decision: {other}");
            "GitHub couldn't be reached to check the approver and the pull request. Try again in a moment.".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amplify_urls_follow_the_default_domain() {
        assert_eq!(
            amplify_url("d4ows", "feature/preview"),
            "https://feature-preview.d4ows.amplifyapp.com"
        );
    }

    #[test]
    fn only_an_approval_needs_a_satisfied_gate() {
        assert!(!allowed_states(true).contains(&RunState::Blocked));
        assert!(allowed_states(false).contains(&RunState::Blocked));
        assert!(!allowed_states(false).contains(&RunState::ReleaseReady));
    }
}
