//! Job dispatch (PRD FR-07): starts a planned run's ready nodes as GitHub
//! Actions workflow runs on the default branch, pinned to the run's commit.
//!
//! A run is claimed (`Dispatching`) with a conditional write before anything
//! is sent, so a webhook retry and a button press can't both dispatch it.

use intent_core::dispatch::{Job, JobStatus, latest, next_attempt, ready, request};
use intent_github::GitHubError;

use crate::AppState;
use crate::store::{RunState, StoreError, StoredRun, Transition};

/// States a dispatch may start from. `Executing` lets later stages start as
/// results arrive (FR-08).
const DISPATCHABLE: &[RunState] = &[
    RunState::Planned,
    RunState::DispatchFailed,
    RunState::Executing,
];

/// Dispatches every ready node of the run. `installation_id` overrides the
/// run's own (a session's is fresh after a reconnect). Returns the run as
/// stored afterwards; `None` when there's no such run.
pub async fn dispatch_ready(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    installation_id: Option<u64>,
) -> Result<Option<StoredRun>, StoreError> {
    // Only a plan that fits its limits may start anything.
    let claim = state
        .store
        .transition(repository_id, run_id, DISPATCHABLE, &|run| {
            if run.plan.as_ref().is_some_and(|p| p.within_limits) {
                run.status = RunState::Dispatching;
            }
        })
        .await?;
    let run = match claim {
        Transition::Missing => return Ok(None),
        Transition::Unchanged(run) => return Ok(Some(run)),
        Transition::Changed(run) if run.status != RunState::Dispatching => return Ok(Some(run)),
        Transition::Changed(run) => run,
    };

    let jobs = start_jobs(state, &run, installation_id.unwrap_or(run.installation_id)).await;
    let outcome = summarize(&jobs);
    let finished = state
        .store
        .transition(
            repository_id,
            run_id,
            &[RunState::Dispatching],
            &move |run| {
                run.jobs = jobs.clone();
                match &outcome {
                    Ok(()) => {
                        run.status = RunState::Executing;
                        run.dispatch_error = None;
                        crate::collector::settle(run);
                    }
                    Err(message) => {
                        run.status = RunState::DispatchFailed;
                        run.dispatch_error = Some(message.clone());
                    }
                }
            },
        )
        .await?;
    Ok(match finished {
        Transition::Changed(run) | Transition::Unchanged(run) => Some(run),
        Transition::Missing => None,
    })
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
        .any(|n| intent_core::dispatch::workflow_for(&n.id) == Some("intent-preview.yml"));
    let preview = if needs_preview {
        preview_ready(state, run, installation_id).await
    } else {
        Ok(())
    };
    for node in nodes {
        let attempt = next_attempt(&jobs, &node.id);
        let started = async {
            let request = request(&node, &run.id, &run.head_sha, attempt)?;
            if request.workflow == "intent-preview.yml" {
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
        let workflow = intent_core::dispatch::workflow_for(&node.id)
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
            },
        });
    }
    jobs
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
            "The workflow isn't on the default branch. Add intent-ci.yml and intent-preview.yml (step 2), then dispatch again.".into()
        }
        GitHubError::Api { status: 422, endpoint } if endpoint.contains("dispatches") => {
            "GitHub refused the workflow inputs. Make sure the workflow files match Intent's templates.".into()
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
