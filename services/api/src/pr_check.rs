//! The "Stackspan release gate" check on the pull request, through GitHub's
//! Checks API. Made required in a ruleset, it keeps the pull request from
//! merging until the gate is satisfied and a maintainer has approved.
//!
//! It only reports: nothing a run does depends on it, so a GitHub outage or a
//! missing permission leaves the check out of date and the run unaffected.
//!
//! - Every change of a run queues one `Task::Report`. Reports for one pull
//!   request share a message group, so they run one at a time, and each posts
//!   the run as it is then, not as it was when queued.
//! - What was posted is its own record, not a field of the run: some saves of
//!   a run replace it whole, and a report must never race with those.
//! - A check is never reopened. A run that starts again after its check was
//!   completed (a retry) gets a new one; GitHub goes by the newest.
//! - A replaced run's check ends as `cancelled`, before the new run's is
//!   created. `neutral` would count as passing.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stackspan_core::dispatch::{JobStatus, latest};
use stackspan_github::GitHubError;

use crate::AppState;
use crate::queue::Task;
use crate::store::{RunState, StoreError, StoredRun};

pub const NAME: &str = "Stackspan release gate";

/// What was last posted for a run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostedCheck {
    /// GitHub's check run; `None` when GitHub refused to create it.
    pub id: Option<u64>,
    /// `Report::fingerprint` of what was posted, or refused for good.
    pub fingerprint: String,
    pub completed: bool,
}

/// A run as its check shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    conclusion: Option<&'static str>,
    output: Output,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Output {
    title: String,
    summary: String,
}

impl Report {
    fn fingerprint(&self) -> String {
        let json = serde_json::to_vec(self).expect("a report serializes");
        Sha256::digest(json)
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// What the check says about `run`. The pull request can be public, so it
/// never names who decided or quotes their note.
pub fn describe(run: &StoredRun) -> Report {
    let jobs = latest(&run.jobs);
    let nodes = run.plan.as_ref().map_or(&[][..], |p| &p.nodes);
    let passed = nodes
        .iter()
        .filter(|n| {
            jobs.get(n.id.as_str())
                .is_some_and(|j| j.status == JobStatus::Succeeded)
        })
        .count();
    let checks = if nodes.len() == 1 { "check" } else { "checks" };
    let progress = format!("{passed} of {} {checks} passed", nodes.len());

    const QUEUED: (&str, Option<&str>) = ("queued", None);
    const RUNNING: (&str, Option<&str>) = ("in_progress", None);
    const FAILED: (&str, Option<&str>) = ("completed", Some("failure"));
    let or = |text: &Option<String>, default: &str| text.clone().unwrap_or(default.into());
    let ((status, conclusion), title, detail) = match run.status {
        RunState::Queued => (QUEUED, "Reading the change".into(), String::new()),
        RunState::Analyzed => (QUEUED, "Planning the checks".into(), String::new()),
        RunState::Planned => match &run.waiting {
            Some(waiting) => (QUEUED, "Waiting to start".into(), waiting.reason.clone()),
            None => (QUEUED, "Checks planned".into(), String::new()),
        },
        RunState::Dispatching | RunState::Executing => (RUNNING, progress, String::new()),
        RunState::AwaitingApproval | RunState::ChecksPassed => (
            RUNNING,
            "Waiting for a maintainer's approval".into(),
            "Every check the policy requires passed. A maintainer approves or rejects this commit in Stackspan.".into(),
        ),
        RunState::ReleaseReady => (
            ("completed", Some("success")),
            "Approved: release-ready".into(),
            "Every check the policy requires passed, and a maintainer approved this commit. Stackspan deployed nothing to production.".into(),
        ),
        RunState::Rejected => (
            FAILED,
            "Rejected by a maintainer".into(),
            "Push a new commit to start another run.".into(),
        ),
        RunState::Blocked => (
            FAILED,
            "Blocked by the release policy".into(),
            run.gate
                .as_ref()
                .map(|g| {
                    let blockers = g.all_blockers();
                    blockers.iter().map(|b| format!("- {b}\n")).collect()
                })
                .unwrap_or_default(),
        ),
        RunState::ChecksFailed => {
            let failed = nodes.iter().find_map(|n| {
                jobs.get(n.id.as_str()).filter(|j| {
                    matches!(j.status, JobStatus::Failed | JobStatus::Inconclusive)
                })
            });
            match failed {
                Some(job) if job.status == JobStatus::Failed => (
                    FAILED,
                    format!("{} failed", job.node_id),
                    or(&job.error, ""),
                ),
                Some(job) => (
                    FAILED,
                    format!("{} didn't count", job.node_id),
                    or(&job.error, ""),
                ),
                None => (FAILED, "A check didn't pass".into(), String::new()),
            }
        }
        RunState::AnalysisFailed => (
            FAILED,
            "The change couldn't be read".into(),
            or(&run.analysis_error, ""),
        ),
        RunState::DispatchFailed => (
            FAILED,
            "The checks couldn't start".into(),
            or(&run.dispatch_error, ""),
        ),
        RunState::LimitReached => (
            FAILED,
            "Stopped at a limit".into(),
            run.limit
                .as_ref()
                .map(|l| l.message.clone())
                .unwrap_or_default(),
        ),
        RunState::Superseded => (
            ("completed", Some("cancelled")),
            "Replaced by a newer run".into(),
            String::new(),
        ),
    };

    let mut summary = detail;
    if !nodes.is_empty() {
        if !summary.is_empty() {
            summary.push_str("\n\n");
        }
        summary.push_str("| Check | Result |\n|---|---|\n");
        for node in nodes {
            let job = jobs.get(node.id.as_str());
            let result = match job.map(|j| j.status) {
                None => "Not started",
                Some(JobStatus::Dispatched) => "Running",
                Some(JobStatus::DispatchFailed) => "Couldn't start",
                Some(JobStatus::Succeeded) => "Passed",
                Some(JobStatus::Failed) => "Failed",
                Some(JobStatus::Inconclusive) => "Didn't count",
            };
            let result = match job.and_then(|j| j.html_url.as_ref()) {
                Some(url) => format!("[{result}]({url})"),
                None => result.into(),
            };
            summary.push_str(&format!("| `{}` | {result} |\n", node.id));
        }
    }
    if summary.is_empty() {
        // GitHub requires one.
        summary = title.clone();
    }
    Report {
        status,
        conclusion,
        output: Output { title, summary },
    }
}

/// Queues a report when `run`'s check doesn't show it yet. Call it after
/// anything that may have changed a run.
pub fn report<'a>(
    state: &'a AppState,
    run: &'a StoredRun,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    // Boxed with a named type: the queued task runs code that leads here.
    Box::pin(async move {
        // The run that replaced it closes its check.
        if state.github.is_none() || run.status == RunState::Superseded {
            return;
        }
        let fingerprint = describe(run).fingerprint();
        match state.store.posted_check(run.repository_id, &run.id).await {
            Ok(Some(posted)) if posted.fingerprint == fingerprint => return,
            Ok(_) => {}
            Err(_) => return,
        }
        let task = Task::Report {
            repository_id: run.repository_id,
            run_id: run.id.clone(),
            pull_request: run.number,
        };
        let cause = format!("{}-{fingerprint}-{}", run.id, run.version);
        state.enqueue(task, &cause).await;
    })
}

/// Posts the run's current state. An error means GitHub or the database
/// couldn't be reached, so it should be tried again.
pub async fn publish(state: &AppState, repository_id: u64, run_id: &str) -> Result<(), StoreError> {
    // In process there's no message group to keep reports apart.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = ONE_AT_A_TIME.lock().await;

    let Some(github) = &state.github else {
        return Ok(());
    };
    // Posting takes a moment; if the run moved on meanwhile, post that too.
    for _ in 0..3 {
        let Some(run) = state.store.run(repository_id, run_id).await? else {
            return Ok(());
        };
        if run.status == RunState::Superseded {
            return Ok(());
        }
        let report = describe(&run);
        let fingerprint = report.fingerprint();
        let posted = state.store.posted_check(repository_id, run_id).await?;
        if posted
            .as_ref()
            .is_some_and(|p| p.fingerprint == fingerprint)
        {
            return Ok(());
        }
        let completed = report.status == "completed";
        let open = posted.and_then(|p| p.id.filter(|_| completed || !p.completed));
        let result = async {
            let token = github
                .client
                .checks_token(&github.config, run.installation_id, repository_id)
                .await?;
            if open.is_none() {
                close_replaced(state, github, &token, &run).await?;
            }
            let mut body = serde_json::to_value(&report).expect("a report serializes");
            let (details_url, note) = links(state, &run);
            body["name"] = NAME.into();
            body["details_url"] = details_url.into();
            if let Some(note) = note {
                let summary = format!("{}\n\n{note}", report.output.summary);
                body["output"]["summary"] = summary.into();
            }
            if let Some(id) = open {
                github
                    .client
                    .update_check_run(&token, &run.repository, id, &body)
                    .await?;
                return Ok(id);
            }
            body["head_sha"] = run.head_sha.clone().into();
            body["external_id"] = run.id.clone().into();
            github
                .client
                .create_check_run(&token, &run.repository, &body)
                .await
        }
        .await;
        let id = match result {
            Ok(id) => Some(id),
            Err(err) => {
                eprintln!("pull request check for run {run_id}: {}", explain(&err));
                if is_temporary(&err) {
                    return Err(StoreError::Unavailable);
                }
                // Refused: asking again for the same state won't help. The
                // run's next change tries again.
                open
            }
        };
        let posted = PostedCheck {
            id,
            fingerprint,
            completed: completed && id.is_some(),
        };
        state
            .store
            .save_posted_check(repository_id, run_id, &posted)
            .await?;
    }
    Ok(())
}

/// Ends the checks of the runs `run` replaced, newest first. Runs replaced
/// before they had a check are skipped; the first one that had a check closed
/// those before it.
async fn close_replaced(
    state: &AppState,
    github: &crate::GitHub,
    token: &stackspan_github::InstallationToken,
    run: &StoredRun,
) -> Result<(), GitHubError> {
    // Only tidying up: a database problem here isn't worth failing for.
    let Ok(runs) = state.store.runs(run.repository_id).await else {
        return Ok(());
    };
    let mut newer = run.id.clone();
    while let Some(old) = runs
        .iter()
        .find(|r| r.superseded_by.as_deref() == Some(newer.as_str()))
    {
        newer = old.id.clone();
        let Ok(posted) = state.store.posted_check(old.repository_id, &old.id).await else {
            return Ok(());
        };
        let Some((id, posted)) = posted.and_then(|p| Some((p.id?, p))) else {
            continue;
        };
        let report = describe(old);
        let fingerprint = report.fingerprint();
        if posted.fingerprint != fingerprint {
            let body = serde_json::to_value(&report).expect("a report serializes");
            match github
                .client
                .update_check_run(token, &old.repository, id, &body)
                .await
            {
                Ok(()) => {}
                Err(err) if is_temporary(&err) => return Err(err),
                Err(err) => eprintln!("pull request check for run {}: {}", old.id, explain(&err)),
            }
            let closed = PostedCheck {
                id: Some(id),
                fingerprint,
                completed: true,
            };
            let _ = state
                .store
                .save_posted_check(old.repository_id, &old.id, &closed)
                .await;
        }
        break;
    }
    Ok(())
}

/// Where the check leads. The sandbox's pull requests are public and most
/// people who open them can't sign in to it, so theirs is the demo's page,
/// with the maintainers' link beside it.
fn links(state: &AppState, run: &StoredRun) -> (String, Option<String>) {
    let origin = state.web_origin.to_str().unwrap_or_default();
    let dashboard = format!("{origin}/dashboard/runs/{}", run.id);
    match &state.demo {
        Some(demo) if demo.repository_id == run.repository_id => (
            format!("{origin}/dashboard/demo/runs/{}", run.id),
            Some(format!("Maintainers: [open this run]({dashboard})")),
        ),
        _ => (dashboard, None),
    }
}

/// Worth trying again without anything changing.
fn is_temporary(err: &GitHubError) -> bool {
    match err {
        GitHubError::Api { status, .. } => *status == 429 || *status >= 500,
        GitHubError::Transport(_) => true,
        _ => false,
    }
}

fn explain(err: &GitHubError) -> String {
    match err {
        GitHubError::Api {
            status: 403 | 422,
            endpoint,
        } if endpoint.contains("access_tokens") => {
            "the GitHub App can't post checks. In the app's settings, set Checks to Read and write, then accept the new permission on the installation.".into()
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(status: &str) -> StoredRun {
        let node = |id: &str| json!({ "id": id, "depends_on": [], "origin": { "kind": "required" }, "reason": "r" });
        let job = |id: &str, status: &str| {
            json!({ "node_id": id, "attempt": 1, "workflow": "stackspan-ci.yml", "status": status,
                    "workflow_run_id": 9, "html_url": "https://github.com/o/r/actions/runs/9",
                    "dispatched_at": 1, "error": "The check failed." })
        };
        serde_json::from_value(json!({
            "id": "1700000000000-abcdef0", "repository_id": 1, "repository": "o/r",
            "number": 1, "title": "t", "head_sha": "a", "head_ref": "b", "sender": "s",
            "trigger": "opened", "status": status, "created_at": 0, "superseded_by": null,
            "plan": { "revision": 1, "policy_version": null, "summary": "s", "planner": "policy",
                      "corrections": [], "estimated_minutes": 1, "within_limits": true,
                      "nodes": [node("build"), node("dependency_scan")] },
            "jobs": [job("build", "succeeded"), job("dependency_scan", "failed")]
        }))
        .unwrap()
    }

    #[test]
    fn only_an_approved_run_passes() {
        for status in [
            "queued",
            "analyzed",
            "analysis_failed",
            "planned",
            "dispatching",
            "executing",
            "dispatch_failed",
            "checks_passed",
            "checks_failed",
            "awaiting_approval",
            "blocked",
            "rejected",
            "limit_reached",
            "superseded",
        ] {
            let report = describe(&run(status));
            // GitHub counts these three as passing.
            assert!(
                !matches!(report.conclusion, Some("success" | "neutral" | "skipped")),
                "{status}"
            );
            assert_eq!(
                report.status == "completed",
                report.conclusion.is_some(),
                "{status}"
            );
            assert!(!report.output.summary.is_empty(), "{status}");
        }
        assert_eq!(describe(&run("release_ready")).conclusion, Some("success"));
    }

    #[test]
    fn it_says_what_is_happening() {
        assert_eq!(
            describe(&run("executing")).output.title,
            "1 of 2 checks passed"
        );
        let failed = describe(&run("checks_failed"));
        assert_eq!(failed.output.title, "dependency_scan failed");
        assert!(failed.output.summary.contains("The check failed."));
        assert!(
            failed.output.summary.contains(
                "| `dependency_scan` | [Failed](https://github.com/o/r/actions/runs/9) |"
            )
        );
    }
}
