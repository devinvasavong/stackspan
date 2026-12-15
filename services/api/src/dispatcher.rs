//! Job dispatch (PRD FR-07): starts a planned run's ready nodes as GitHub
//! Actions workflow runs on the default branch, pinned to the run's commit.
//!
//! A run is claimed (`Dispatching`, with a claim id and time) by a
//! conditional write before anything is sent, so a webhook retry and a button
//! press can't both dispatch it, and only the claim's holder saves the result.
//!
//! If the dispatcher dies between the claim and the save (a Lambda timeout, a
//! crash), the run would stay `Dispatching` with no record of what started.
//! A claim older than `CLAIM_LEASE_SECONDS` can't still be in progress, so
//! the next dispatch (the queue's retry, or the run page's button) takes it
//! over. Before starting a node it asks GitHub whether that node's workflow
//! run already exists, by the title Stackspan's workflows give themselves
//! (`… <run>/<node> #<attempt>`), and records it instead of starting it twice.

use std::collections::HashMap;

use stackspan_core::dispatch::{Job, JobStatus, latest, next_attempt, ready, request};
use stackspan_github::{GitHubError, InstallationToken, ListedRun};

use crate::limits::{Admission, acquire, checks_today, is_active, over_check_budget, start_next};
use crate::store::{DispatchClaim, RunState, StoreError, StoredRun, Transition};
use crate::{AppState, GitHub};

/// The API answers within 30 seconds and the worker stops at 120: a claim
/// this old belongs to a dispatch that is no longer running.
pub const CLAIM_LEASE_SECONDS: u64 = 300;

/// States of a run that hasn't started any check.
const NOT_STARTED: &[RunState] = &[RunState::Planned, RunState::DispatchFailed];

/// States a dispatch may start from. `Executing` lets later stages start as
/// results arrive (FR-08); `Dispatching` only once its claim is stale.
const CLAIMABLE: &[RunState] = &[
    RunState::Planned,
    RunState::DispatchFailed,
    RunState::Executing,
    RunState::Dispatching,
];

/// Whether a `Dispatching` run's claim has outlived any dispatcher. A run
/// left `Dispatching` by a version that didn't record claims counts as stale.
pub fn claim_is_stale(run: &StoredRun, now: u64) -> bool {
    run.dispatch_claim
        .as_ref()
        .is_none_or(|claim| now.saturating_sub(claim.at) >= CLAIM_LEASE_SECONDS)
}

/// Dispatches every ready node of the run. `installation_id` overrides the
/// run's own (a session's is fresh after a reconnect). Returns the run as
/// stored afterwards; `None` when there's no such run.
pub async fn dispatch_ready(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    installation_id: Option<u64>,
) -> Result<Option<StoredRun>, StoreError> {
    let saved = claim_and_dispatch(state, repository_id, run_id, installation_id).await?;
    if let Some(run) = &saved {
        crate::pr_check::report(state, run).await;
    }
    Ok(saved)
}

async fn claim_and_dispatch(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    installation_id: Option<u64>,
) -> Result<Option<StoredRun>, StoreError> {
    // Only a plan that fits its limits may start anything, and a run another
    // dispatch holds only once that claim is stale.
    let claim_id = new_claim_id();
    let at = now();
    // A run that hasn't started needs one of the repository's concurrency
    // slots first (FR-17); without one it waits, planned.
    let Some(current) = state.store.run(repository_id, run_id).await? else {
        return Ok(None);
    };
    let starting = matches!(current.status, RunState::Planned | RunState::DispatchFailed)
        && current.plan.as_ref().is_some_and(|p| p.within_limits);
    if starting && let Admission::Wait(waiting) = acquire(state, repository_id, run_id, at).await? {
        let saved = state
            .store
            .transition(repository_id, run_id, NOT_STARTED, &move |run| {
                let since = run.waiting.as_ref().map_or(waiting.since, |w| w.since);
                run.status = RunState::Planned;
                run.waiting = Some(crate::limits::Waiting {
                    reason: format!("{} This run starts when one finishes.", waiting.reason),
                    since,
                });
            })
            .await?;
        return Ok(match saved {
            Transition::Changed(run) | Transition::Unchanged(run) => Some(run),
            Transition::Missing => None,
        });
    }
    let claim = state
        .store
        .transition(repository_id, run_id, CLAIMABLE, &|run| {
            let taking_over = run.status == RunState::Dispatching;
            if taking_over && !claim_is_stale(run, at) {
                return;
            }
            if run.plan.as_ref().is_some_and(|p| p.within_limits) {
                run.status = RunState::Dispatching;
                run.waiting = None;
                run.dispatch_claim = Some(DispatchClaim {
                    id: claim_id.clone(),
                    at,
                    recovers: taking_over,
                });
            }
        })
        .await?;
    let ours = |run: &StoredRun| {
        run.status == RunState::Dispatching
            && run
                .dispatch_claim
                .as_ref()
                .is_some_and(|c| c.id == claim_id)
    };
    let run = match claim {
        Transition::Missing => return Ok(None),
        Transition::Unchanged(run) => return Ok(Some(run)),
        Transition::Changed(run) if !ours(&run) => return Ok(Some(run)),
        Transition::Changed(run) => run,
    };

    // The repository's daily budget of GitHub Actions runs (FR-17).
    let ready_now = run
        .plan
        .as_ref()
        .map_or(0, |plan| ready(plan, &run.jobs).len() as u32);
    let used = checks_today(&state.store.runs(repository_id).await?, at);
    if let Some(hit) = over_check_budget(used, ready_now, &state.limits, at) {
        let stopped = state
            .store
            .transition(
                repository_id,
                run_id,
                &[RunState::Dispatching],
                &move |run| {
                    if run.dispatch_claim.as_ref().is_none_or(|c| c.id != claim_id) {
                        return;
                    }
                    run.dispatch_claim = None;
                    run.status = RunState::LimitReached;
                    run.limit = Some(hit.clone());
                },
            )
            .await?;
        start_next(state, repository_id).await;
        return Ok(match stopped {
            Transition::Changed(run) | Transition::Unchanged(run) => Some(run),
            Transition::Missing => None,
        });
    }

    let jobs = start_jobs(state, &run, installation_id.unwrap_or(run.installation_id)).await;
    let outcome = summarize(&jobs);
    // Adopted runs may already be finished, so the run can settle here.
    let policy = crate::collector::planned_policy(state, &run).await?;
    let finished = state
        .store
        .transition(
            repository_id,
            run_id,
            &[RunState::Dispatching],
            &move |run| {
                // Someone took over a claim we held too long: theirs is the
                // record now, and they found what we started.
                if run.dispatch_claim.as_ref().is_none_or(|c| c.id != claim_id) {
                    return;
                }
                run.dispatch_claim = None;
                run.jobs = jobs.clone();
                match &outcome {
                    Ok(()) => {
                        run.status = RunState::Executing;
                        run.dispatch_error = None;
                        crate::collector::settle(run, &policy);
                    }
                    Err(message) => {
                        run.status = RunState::DispatchFailed;
                        run.dispatch_error = Some(message.clone());
                    }
                }
            },
        )
        .await?;
    let run = match finished {
        Transition::Changed(run) | Transition::Unchanged(run) => run,
        Transition::Missing => return Ok(None),
    };
    // Settled or failed right away: its slot is free for the next run.
    if !is_active(run.status) {
        start_next(state, repository_id).await;
    }
    Ok(Some(run))
}

/// The run's jobs after trying every ready node once.
async fn start_jobs(state: &AppState, run: &StoredRun, installation_id: u64) -> Vec<Job> {
    let mut jobs = run.jobs.clone();
    let Some(plan) = &run.plan else { return jobs };
    let nodes: Vec<_> = ready(plan, &jobs).into_iter().cloned().collect();
    if nodes.is_empty() {
        return jobs;
    }
    let token = match (&state.github, installation_id, run.base_ref.is_empty()) {
        (None, ..) => Err("GitHub isn't configured on the API.".to_string()),
        (_, 0, _) => Err("This run has no GitHub App installation. Reconnect the repository, then dispatch again.".into()),
        (_, _, true) => Err("The repository's default branch isn't known for this run. Push again to start a new run.".into()),
        (Some(github), ..) => github
            .client
            .actions_token(&github.config, installation_id, run.repository_id)
            .await
            .map_err(|err| explain(&err)),
    };
    // The preview workflow refuses to run without its repository variables;
    // say which ones before starting it, rather than after it fails.
    let needs_preview = nodes
        .iter()
        .any(|n| stackspan_core::dispatch::workflow_for(&n.id) == Some("stackspan-preview.yml"));
    let preview = if needs_preview {
        preview_ready(state, run, installation_id).await
    } else {
        Ok(())
    };
    let recovering = run.dispatch_claim.as_ref().is_some_and(|c| c.recovers);
    let mut listed = HashMap::new();
    for node in nodes {
        let attempt = next_attempt(&jobs, &node.id);
        let workflow = stackspan_core::dispatch::workflow_for(&node.id).unwrap_or_default();
        if recovering && let (Some(github), Ok(token)) = (&state.github, &token) {
            let found =
                already_started(&mut listed, github, token, run, workflow, &node.id, attempt).await;
            match found {
                Ok(None) => {}
                Ok(Some(started)) => {
                    jobs.push(Job {
                        node_id: node.id.clone(),
                        attempt,
                        workflow: workflow.to_string(),
                        status: JobStatus::Dispatched,
                        workflow_run_id: Some(started.id),
                        html_url: Some(started.html_url),
                        dispatched_at: now(),
                        error: None,
                        evidence: None,
                        failure: None,
                    });
                    continue;
                }
                // Starting it now could run it twice: leave it for a person.
                Err(message) => {
                    jobs.push(Job {
                        node_id: node.id.clone(),
                        attempt,
                        workflow: workflow.to_string(),
                        status: JobStatus::DispatchFailed,
                        workflow_run_id: None,
                        html_url: None,
                        dispatched_at: now(),
                        error: Some(message),
                        evidence: None,
                        failure: None,
                    });
                    continue;
                }
            }
        }
        let started = async {
            let request = request(&node, &run.id, &run.head_sha, attempt, &jobs)?;
            if request.workflow == "stackspan-preview.yml" {
                preview.clone()?;
            }
            let token = token.as_ref().map_err(Clone::clone)?;
            let github = state.github.as_ref().expect("a token implies GitHub");
            let dispatched = github
                .client
                .dispatch_workflow(
                    token,
                    &run.repository,
                    request.workflow,
                    &run.base_ref,
                    &request.inputs,
                )
                .await
                .map_err(|err| explain(&err))?;
            Ok::<_, String>((request.workflow, dispatched))
        }
        .await;
        let workflow = stackspan_core::dispatch::workflow_for(&node.id)
            .unwrap_or_default()
            .to_string();
        jobs.push(match started {
            Ok((_, dispatched)) => Job {
                node_id: node.id.clone(),
                attempt,
                workflow,
                status: JobStatus::Dispatched,
                workflow_run_id: dispatched.as_ref().map(|d| d.workflow_run_id),
                html_url: dispatched.map(|d| d.html_url),
                dispatched_at: now(),
                error: None,
                evidence: None,
                failure: None,
            },
            Err(message) => Job {
                node_id: node.id.clone(),
                attempt,
                workflow,
                status: JobStatus::DispatchFailed,
                workflow_run_id: None,
                html_url: None,
                dispatched_at: now(),
                error: Some(message),
                evidence: None,
                failure: None,
            },
        });
    }
    jobs
}

/// The workflow run a dead dispatch already started for this node and
/// attempt, found by its title. Each workflow file's list is read once.
async fn already_started(
    listed: &mut HashMap<String, Result<Vec<ListedRun>, String>>,
    github: &GitHub,
    token: &InstallationToken,
    run: &StoredRun,
    workflow: &str,
    node_id: &str,
    attempt: u32,
) -> Result<Option<ListedRun>, String> {
    if !listed.contains_key(workflow) {
        let runs = github
            .client
            .dispatched_runs(token, &run.repository, workflow, &run.base_ref)
            .await
            .map_err(|err| {
                format!(
                    "A dispatch stopped partway, and GitHub couldn't say whether this check had started ({}). Check the repository's Actions tab, then dispatch again.",
                    explain(&err)
                )
            });
        listed.insert(workflow.to_string(), runs);
    }
    let title = format!("{}/{} #{}", run.id, node_id, attempt);
    match &listed[workflow] {
        Ok(runs) => Ok(runs
            .iter()
            .find(|r| r.display_title.ends_with(&title))
            .cloned()),
        Err(message) => Err(message.clone()),
    }
}

/// A random claim id: 16 hex characters.
fn new_claim_id() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("the OS provides randomness");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether the repository is set up for the preview workflow: a saved, valid
/// target and matching repository variables. If GitHub can't say (no
/// Variables permission, an outage), the workflow's own check decides.
async fn preview_ready(
    state: &AppState,
    run: &StoredRun,
    installation_id: u64,
) -> Result<(), String> {
    use crate::onboarding::{VariablesCheck, check_repository_variables};
    let stored = state
        .store
        .preview_target(run.repository_id)
        .await
        .map_err(|_| "Couldn't read the preview target. Dispatch again in a moment.".to_string())?
        .ok_or("No preview target is saved. Set one up under Previews → Preview target, then dispatch again.")?;
    let target = stored.target.validate(&run.base_ref).target.ok_or(
        "The saved preview target is no longer valid. Fix it under Previews → Preview target, then dispatch again.",
    )?;
    let Some(github) = &state.github else {
        return Ok(());
    };
    match check_repository_variables(
        github,
        installation_id,
        run.repository_id,
        &run.repository,
        &target,
    )
    .await
    {
        VariablesCheck::Checked {
            ready: false,
            variables,
        } => {
            let wrong: Vec<&str> = variables
                .iter()
                .filter(|v| !v.matches)
                .map(|v| v.name)
                .collect();
            Err(format!(
                "The preview needs these repository variables: {}. Set them in the repository's Settings → Secrets and variables → Actions → Variables (Previews → Preview target lists the values), then dispatch again.",
                wrong.join(", ")
            ))
        }
        _ => Ok(()),
    }
}

/// `Ok` when something is running, or nothing failed to start; otherwise
/// the first reason, so the run can be dispatched again instead of waiting
/// on nothing.
fn summarize(jobs: &[Job]) -> Result<(), String> {
    let latest = latest(jobs);
    if latest.values().any(|j| j.status == JobStatus::Dispatched)
        || latest
            .values()
            .all(|j| j.status != JobStatus::DispatchFailed)
    {
        return Ok(());
    }
    Err(latest
        .values()
        .filter(|j| j.status == JobStatus::DispatchFailed)
        .find_map(|j| j.error.clone())
        .unwrap_or_else(|| "No job could be started.".into()))
}

fn explain(err: &GitHubError) -> String {
    match err {
        GitHubError::Api { status: 403 | 422, endpoint } if endpoint.contains("access_tokens") => {
            "The GitHub App can't start workflows yet. In the app's settings, under Permissions → Repository, set Actions to Read and write, then accept the new permission on the installation.".into()
        }
        GitHubError::Api { status: 404, endpoint } if endpoint.contains("dispatches") => {
            "The workflow isn't on the default branch. Add stackspan-ci.yml and stackspan-preview.yml (step 2), then dispatch again.".into()
        }
        GitHubError::Api { status: 422, endpoint } if endpoint.contains("dispatches") => {
            "GitHub refused the workflow inputs. Make sure the workflow files match Stackspan's templates.".into()
        }
        other => {
            eprintln!("dispatch: {other}");
            "GitHub couldn't start the workflow right now. Dispatch again in a moment.".into()
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}
