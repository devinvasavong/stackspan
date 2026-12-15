//! Result collection (PRD FR-08): reads each running job's workflow run from
//! GitHub's API, judges it with `stackspan_core::results`, saves the outcome and
//! its evidence, then starts whatever the results unblocked.
//!
//! Triggered by a `workflow_run` webhook (the delivery only says which run
//! to look at: the result itself is always read from the API) or by the
//! dashboard while a run executes.

use stackspan_core::dispatch::{JobStatus, latest, ready};
use stackspan_core::failure::{Failure, FailureClass, classify_step, retries_automatically};
use stackspan_core::release::{Gate, GateInput, evaluate};
use stackspan_core::release_policy::PolicyDocument;
use stackspan_core::replan::{Adaptation, adapt};
use stackspan_core::results::{
    ArtifactRef, Evidence, ObservedRun, Outcome, Progress, evidence_artifact, judge, progress,
    reported_deployment_id, reported_dropped_columns,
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
    failure: Option<Failure>,
}

/// Collects results for one run. `installation_id` overrides the run's own.
/// Returns the run as stored afterwards; `None` when there's no such run.
pub async fn collect(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    installation_id: Option<u64>,
) -> Result<Option<StoredRun>, StoreError> {
    let saved = collect_results(state, repository_id, run_id, installation_id).await?;
    if let Some(run) = &saved {
        crate::pr_check::report(state, run).await;
    }
    Ok(saved)
}

async fn collect_results(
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
    let policy = planned_policy(state, &run).await?;
    let limits = policy.release.limits;
    let (max_revisions, max_minutes) = (limits.max_plan_revisions, limits.max_execution_minutes);
    // The server's caps hold whatever the policy says (FR-17).
    let time_limit = crate::limits::execution_minutes(max_minutes, &state.limits);
    let max_retries = limits
        .max_transient_retries_per_node
        .min(state.limits.max_retries_per_check);
    let (finished, problem) = read_results(
        state,
        &run,
        installation_id.unwrap_or(run.installation_id),
        max_retries,
    )
    .await;
    let at = now();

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
                    job.failure = result.failure.clone();
                }
            }
            run.collect_error = problem.clone();
            revise(run, max_revisions, max_minutes);
            settle(run, &policy);
            if run.status == RunState::Executing
                && let Some(hit) = crate::limits::out_of_time(run, time_limit, at)
            {
                run.status = RunState::LimitReached;
                run.limit = Some(hit);
            }
        })
        .await?;
    let run = match saved {
        Transition::Missing => return Ok(None),
        Transition::Changed(run) => {
            if !crate::limits::is_active(run.status) {
                crate::limits::start_next(state, repository_id).await;
            }
            run
        }
        Transition::Unchanged(run) => run,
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

/// The policy version the run was planned under: the recommended policy
/// when none was saved, or when that version can't be found.
pub async fn planned_policy(
    state: &AppState,
    run: &StoredRun,
) -> Result<PolicyDocument, StoreError> {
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
    };
    Ok(policy.unwrap_or_else(PolicyDocument::starter))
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
/// Passing every planned check isn't enough: the release gate then judges
/// the run against `policy` on its own (FR-11).
pub fn settle(run: &mut StoredRun, policy: &PolicyDocument) {
    if run.status != RunState::Executing {
        return;
    }
    let Some(plan) = &run.plan else { return };
    let passed = match progress(plan, &run.jobs) {
        Progress::Running => return,
        Progress::Passed => true,
        Progress::Stopped => false,
    };
    let gate = gate(run, policy);
    run.status = match (passed, gate.ready) {
        (true, true) => RunState::AwaitingApproval,
        // Evidence asked for more than the limits allowed, or the plan
        // missed something the policy requires.
        (true, false) => RunState::Blocked,
        (false, _) => RunState::ChecksFailed,
    };
    run.gate = Some(gate);
}

/// The release gate's verdict on `run` as it stands.
pub fn gate(run: &StoredRun, policy: &PolicyDocument) -> Gate {
    evaluate(&GateInput {
        policy,
        policy_version: run.plan.as_ref().and_then(|p| p.policy_version),
        head_sha: &run.head_sha,
        analysis: run.analysis.as_ref(),
        plan_revision: run.plan.as_ref().map_or(0, |p| p.revision),
        revisions: &run.revisions,
        jobs: &run.jobs,
        now: now(),
    })
}

/// Results for every running job that GitHub has finished, and why reading
/// stopped short, if it did.
async fn read_results(
    state: &AppState,
    run: &StoredRun,
    installation_id: u64,
    max_retries: u32,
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
                failure: Some(Failure {
                    class: FailureClass::Integrity,
                    step: None,
                    retry: false,
                    retried_by: None,
                }),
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
            class,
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
            // The health check can't start without it, so a failed read leaves
            // the job to be collected again.
            if status == JobStatus::Succeeded && job.node_id == "deploy_preview" {
                match evidence_summary(github, &token, run, &job, &evidence).await {
                    Ok(summary) => {
                        evidence.deployment_id =
                            summary.as_deref().and_then(reported_deployment_id);
                    }
                    // Missing or oversized: reading it again won't help.
                    Err(GitHubError::Api {
                        status: 404 | 410 | 413,
                        ..
                    }) => {}
                    Err(err) => {
                        problem = Some(explain(&err));
                        continue;
                    }
                }
            }
            let failure = match class {
                None => None,
                Some(class) => {
                    // GitHub said `failure`: the step that failed decides whose
                    // problem it is. Unreadable steps leave it the check's own.
                    let (class, step) = if class == FailureClass::CheckFailed
                        && observed.conclusion.as_deref() == Some("failure")
                    {
                        match github
                            .client
                            .failed_step(&token, &run.repository, workflow_run_id)
                            .await
                        {
                            Ok(step) => (classify_step(step.as_deref()), step),
                            Err(err) => {
                                eprintln!("collect: couldn't read the failed step: {err}");
                                (FailureClass::CheckFailed, None)
                            }
                        }
                    } else {
                        (class, None)
                    };
                    Some(Failure {
                        class,
                        step,
                        retry: retries_automatically(class, job.attempt, max_retries),
                        retried_by: None,
                    })
                }
            };
            finished.push(Finished {
                node_id: job.node_id.clone(),
                attempt: job.attempt,
                status,
                evidence: Some(evidence),
                note,
                failure,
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
    match evidence_summary(github, token, run, job, evidence).await {
        Ok(summary) => summary.map_or_else(Vec::new, |s| reported_dropped_columns(&s)),
        Err(err) => {
            eprintln!("collect: couldn't read the migration report: {err}");
            Vec::new()
        }
    }
}

/// The evidence file a job uploaded; `None` when it uploaded none.
async fn evidence_summary(
    github: &crate::GitHub,
    token: &stackspan_github::InstallationToken,
    run: &StoredRun,
    job: &stackspan_core::dispatch::Job,
    evidence: &Evidence,
) -> Result<Option<Vec<u8>>, GitHubError> {
    let name = evidence_artifact(&job.node_id, job.attempt);
    let Some(artifact) = evidence
        .artifacts
        .iter()
        .find(|a| a.name == name && !a.expired)
    else {
        return Ok(None);
    };
    github
        .client
        .artifact_file(
            token,
            &run.repository,
            artifact.id,
            "stackspan-evidence.json",
            64 * 1024,
        )
        .await
        .map(Some)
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

/// Why a retry wasn't started.
#[derive(Debug)]
pub enum RetryRefusal {
    NotFound,
    NotRetryable(String),
    Storage,
}

impl From<StoreError> for RetryRefusal {
    fn from(_: StoreError) -> Self {
        Self::Storage
    }
}

/// Starts another attempt of `node_id`, asked for by `login` (FR-10). Only
/// an infrastructure or configuration failure can be retried by hand: a
/// failed check needs a new commit, and a result that isn't the dispatched
/// run is never retried.
pub async fn retry(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    node_id: &str,
    login: &str,
    installation_id: u64,
) -> Result<StoredRun, RetryRefusal> {
    use stackspan_core::failure::{MAX_ATTEMPTS, retryable_by_hand};

    let run = state
        .store
        .run(repository_id, run_id)
        .await?
        .ok_or(RetryRefusal::NotFound)?;
    let minutes = crate::limits::execution_minutes(
        planned_policy(state, &run)
            .await?
            .release
            .limits
            .max_execution_minutes,
        &state.limits,
    );
    let at = now();
    let refusal = |run: &StoredRun| -> Option<String> {
        if !RETRYABLE_RUNS.contains(&run.status) {
            return Some("Only a check in a run that is still running or has stopped on a failure can be retried.".into());
        }
        let Some(job) = latest(&run.jobs).get(node_id).copied() else {
            return Some("That check hasn't run in this run.".into());
        };
        let Some(failure) = &job.failure else {
            return Some("That check didn't fail.".into());
        };
        if failure.retry {
            return Some("That check is already being retried.".into());
        }
        if !retryable_by_hand(failure.class) {
            return Some(match failure.class {
                FailureClass::CheckFailed => "The check itself failed. Push a fix to start a new run.".into(),
                _ => "This result isn't the run Stackspan dispatched, so it can't be retried. Push again to start a new run.".into(),
            });
        }
        if job.attempt >= MAX_ATTEMPTS {
            return Some(format!("That check has already run {MAX_ATTEMPTS} times."));
        }
        if crate::limits::out_of_time(run, minutes, at).is_some() {
            return Some(format!(
                "This run has used its {minutes}-minute time limit. Push again to start a new run."
            ));
        }
        None
    };
    if let Some(why) = refusal(&run) {
        return Err(RetryRefusal::NotRetryable(why));
    }
    // A stopped run starts again: it needs a concurrency slot like a new one.
    if !crate::limits::is_active(run.status)
        && let crate::limits::Admission::Wait(waiting) =
            crate::limits::acquire(state, repository_id, run_id, at).await?
    {
        return Err(RetryRefusal::NotRetryable(format!(
            "{} Retry when one of them finishes.",
            waiting.reason
        )));
    }
    let login = login.to_owned();
    let saved = state
        .store
        .transition(repository_id, run_id, RETRYABLE_RUNS, &|run| {
            if refusal(run).is_some() {
                return;
            }
            let attempt = latest(&run.jobs)
                .get(node_id)
                .map(|j| j.attempt)
                .unwrap_or_default();
            if let Some(job) = run
                .jobs
                .iter_mut()
                .find(|j| j.node_id == node_id && j.attempt == attempt)
                && let Some(failure) = job.failure.as_mut()
            {
                failure.retry = true;
                failure.retried_by = Some(login.clone());
            }
            run.status = RunState::Executing;
            run.gate = None;
        })
        .await?;
    match saved {
        Transition::Missing => Err(RetryRefusal::NotFound),
        Transition::Unchanged(run) => Err(RetryRefusal::NotRetryable(
            refusal(&run).unwrap_or_else(|| "The run changed meanwhile. Try again.".into()),
        )),
        Transition::Changed(_) => {
            dispatch_ready(state, repository_id, run_id, Some(installation_id))
                .await?
                .ok_or(RetryRefusal::NotFound)
        }
    }
}

/// Runs whose failed checks may be retried by hand.
const RETRYABLE_RUNS: &[RunState] = &[RunState::Executing, RunState::ChecksFailed];
