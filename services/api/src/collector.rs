//! Result collection (PRD FR-08): reads each running job's workflow run from
//! GitHub's API, judges it with `stackspan_core::results`, saves the outcome and
//! its evidence, then starts whatever the results unblocked.
//!
//! Triggered by a `workflow_run` webhook (the delivery only says which run
//! to look at: the result itself is always read from the API) or by the
//! dashboard while a run executes.

use stackspan_core::dispatch::{JobStatus, latest, ready};
use stackspan_core::replan::{Adaptation, adapt};
use stackspan_core::results::{
    ArtifactRef, Evidence, ObservedRun, Outcome, Progress, evidence_artifact, judge, progress,
    reported_dropped_columns,
};
use stackspan_github::GitHubError;

use crate::AppState;
use crate::dispatcher::{dispatch_ready, now};
use crate::store::{RunState, StoreError, StoredRun, Transition};

const COLLECTABLE: &[RunState] = &[RunState::Executing];

/// One job's finished result, to apply to the stored run.
#[derive(Clone)]
struct Finished {
    node_id: String,
    attempt: u32,
    status: JobStatus,
    evidence: Option<Evidence>,
    note: Option<String>,
}

/// Collects results for one run. `installation_id` overrides the run's own.
/// Returns the run as stored afterwards; `None` when there's no such run.
pub async fn collect(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    installation_id: Option<u64>,
) -> Result<Option<StoredRun>, StoreError> {
    let Some(run) = state.store.run(repository_id, run_id).await? else {
        return Ok(None);
    };
    // A dispatch that died leaves the run `Dispatching`; dispatching again
    // takes it over once its claim is stale (and does nothing before).
    if run.status == RunState::Dispatching {
        return dispatch_ready(state, repository_id, run_id, installation_id).await;
    }
    if run.status != RunState::Executing {
        return Ok(Some(run));
    }
    let (max_revisions, max_minutes) = plan_limits(state, &run).await?;
    let (finished, problem) =
        read_results(state, &run, installation_id.unwrap_or(run.installation_id)).await;

    let saved = state
        .store
        .transition(repository_id, run_id, COLLECTABLE, &move |run| {
            for result in &finished {
                if let Some(job) = run.jobs.iter_mut().find(|j| {
                    j.node_id == result.node_id
                        && j.attempt == result.attempt
                        && j.status == JobStatus::Dispatched
                }) {
                    job.status = result.status;
                    job.evidence = result.evidence.clone();
                    job.error = result.note.clone();
                }
            }
            run.collect_error = problem.clone();
            revise(run, max_revisions, max_minutes);
            settle(run);
        })
        .await?;
    let run = match saved {
        Transition::Missing => return Ok(None),
        Transition::Changed(run) | Transition::Unchanged(run) => run,
    };
    // Results may have unblocked later checks.
    let unblocked = run.status == RunState::Executing
        && run
            .plan
            .as_ref()
            .is_some_and(|plan| !ready(plan, &run.jobs).is_empty());
    if unblocked {
        return dispatch_ready(state, repository_id, run_id, installation_id).await;
    }
    Ok(Some(run))
}

/// The revision and time limits of the policy version the run was planned
/// under (the starter policy's when none was saved).
async fn plan_limits(state: &AppState, run: &StoredRun) -> Result<(u32, u32), StoreError> {
    let version = run.plan.as_ref().and_then(|p| p.policy_version);
    let policy = match version {
        Some(version) => state
            .store
            .list(run.repository_id)
            .await?
            .into_iter()
            .find(|stored| stored.version == version)
            .map(|stored| stored.policy),
        None => None,
    }
    .unwrap_or_else(stackspan_core::release_policy::PolicyDocument::starter);
    let limits = &policy.release.limits;
    Ok((limits.max_plan_revisions, limits.max_execution_minutes))
}

/// Applies the replanning rule to the results so far (FR-09). A revision
/// keeps every node and job; a refused one is recorded once and keeps the
/// run from passing.
fn revise(run: &mut StoredRun, max_revisions: u32, max_minutes: u32) {
    let Some(plan) = &run.plan else { return };
    match adapt(plan, &run.jobs, max_revisions, max_minutes, now()) {
        Adaptation::None => {}
        Adaptation::Revised(plan, record) => {
            run.plan = Some(*plan);
            run.revisions.push(record);
        }
        Adaptation::Refused(record) => {
            let seen = run.revisions.iter().any(|r| {
                r.added.is_empty()
                    && r.evidence_node == record.evidence_node
                    && r.evidence_attempt == record.evidence_attempt
            });
            if !seen {
                run.revisions.push(record);
            }
        }
    }
}

/// Moves an executing run to its final state once nothing more can run.
pub fn settle(run: &mut StoredRun) {
    if run.status != RunState::Executing {
        return;
    }
    let Some(plan) = &run.plan else { return };
    run.status = match progress(plan, &run.jobs) {
        Progress::Running => RunState::Executing,
        // Evidence asked for more checking than the policy allowed.
        Progress::Passed if run.revisions.iter().any(|r| r.added.is_empty()) => {
            RunState::ChecksFailed
        }
        Progress::Passed => RunState::ChecksPassed,
        Progress::Stopped => RunState::ChecksFailed,
    };
}

/// Results for every running job that GitHub has finished, and why reading
/// stopped short, if it did.
async fn read_results(
    state: &AppState,
    run: &StoredRun,
    installation_id: u64,
) -> (Vec<Finished>, Option<String>) {
    let running: Vec<_> = latest(&run.jobs)
        .into_values()
        .filter(|j| j.status == JobStatus::Dispatched)
        .cloned()
        .collect();
    let mut finished = Vec::new();
    if running.is_empty() {
        return (finished, None);
    }
    let Some(github) = &state.github else {
        return (finished, Some("GitHub isn't configured on the API.".into()));
    };
    let token = match github
        .client
        .actions_token(&github.config, installation_id, run.repository_id)
        .await
    {
        Ok(token) => token,
        Err(err) => return (finished, Some(explain(&err))),
    };

    let mut problem = None;
    for job in running {
        let Some(workflow_run_id) = job.workflow_run_id else {
            finished.push(Finished {
                node_id: job.node_id.clone(),
                attempt: job.attempt,
                status: JobStatus::Inconclusive,
                evidence: None,
                note: Some("GitHub didn't say which workflow run it started, so no result can be matched to this check.".into()),
            });
            continue;
        };
        let observed = match github
            .client
            .workflow_run(&token, &run.repository, workflow_run_id)
            .await
        {
            Ok(found) => ObservedRun {
                id: found.id,
                repository_id: found.repository.id,
                event: found.event,
                path: found.path,
                head_branch: found.head_branch,
                head_sha: found.head_sha,
                status: found.status.unwrap_or_default(),
                conclusion: found.conclusion,
                run_attempt: found.run_attempt,
                html_url: found.html_url,
            },
            Err(err) => {
                problem = Some(explain(&err));
                continue;
            }
        };
        let artifacts = if observed.status == "completed" {
            match github
                .client
                .workflow_run_artifacts(&token, &run.repository, workflow_run_id)
                .await
            {
                Ok(found) => found
                    .into_iter()
                    .map(|a| ArtifactRef {
                        id: a.id,
                        name: a.name,
                        digest: a.digest,
                        size_in_bytes: a.size_in_bytes,
                        expired: a.expired,
                    })
                    .collect(),
                Err(err) => {
                    problem = Some(explain(&err));
                    continue;
                }
            }
        } else {
            Vec::new()
        };
        if let Outcome::Finished {
            status,
            mut evidence,
            note,
        } = judge(
            &job,
            run.repository_id,
            &run.base_ref,
            &run.head_sha,
            &observed,
            &artifacts,
            now(),
        ) {
            if status == JobStatus::Succeeded && job.node_id == "migration_compatibility" {
                evidence.dropped_columns =
                    reported_columns(github, &token, run, &job, &evidence).await;
            }
            finished.push(Finished {
                node_id: job.node_id.clone(),
                attempt: job.attempt,
                status,
                evidence: Some(evidence),
                note,
            });
        }
    }
    (finished, problem)
}

/// What the migration job reported dropping, from its evidence summary. Not
/// trusted for pass or fail; read only so it can add checks. Unreadable or
/// missing reads as nothing reported.
async fn reported_columns(
    github: &crate::GitHub,
    token: &stackspan_github::InstallationToken,
    run: &StoredRun,
    job: &stackspan_core::dispatch::Job,
    evidence: &Evidence,
) -> Vec<String> {
    let name = evidence_artifact(&job.node_id, job.attempt);
    let Some(artifact) = evidence
        .artifacts
        .iter()
        .find(|a| a.name == name && !a.expired)
    else {
        return Vec::new();
    };
    match github
        .client
        .artifact_file(
            token,
            &run.repository,
            artifact.id,
            "stackspan-evidence.json",
            64 * 1024,
        )
        .await
    {
        Ok(summary) => reported_dropped_columns(&summary),
        Err(err) => {
            eprintln!("collect: couldn't read {name}: {err}");
            Vec::new()
        }
    }
}

fn explain(err: &GitHubError) -> String {
    match err {
        GitHubError::Api { status: 403 | 422, endpoint } if endpoint.contains("access_tokens") => {
            "The GitHub App can't read workflow runs. In the app's settings, set Actions to Read and write, then accept the new permission on the installation.".into()
        }
        GitHubError::Api { status: 404, .. } => {
            "GitHub no longer has one of this run's workflow runs. It may have been deleted.".into()
        }
        other => {
            eprintln!("collect: {other}");
            "GitHub couldn't be reached to read results. Stackspan tries again on the next update.".into()
        }
    }
}
