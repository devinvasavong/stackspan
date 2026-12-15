//! Operational limits (FR-17): caps the server enforces whatever a
//! repository's policy says, because the policy lives in the repository and
//! anyone who can push could raise it.
//!
//! - **Concurrency**: at most `max_active_runs` runs of a repository are
//!   dispatching or executing at once. A run past the cap waits, `Planned`
//!   with `waiting` set, and starts when a slot frees (see `acquire`).
//! - **Execution time**: a run stops, `LimitReached`, once it has run longer
//!   than its policy's `max_execution_minutes` or the server's cap, whichever
//!   is lower. Checks still running in GitHub finish there, but their results
//!   no longer count.
//! - **Retries**: automatic retries per check are the policy's, capped by the
//!   server's.
//! - **Daily budgets**, per repository, per UTC day: GitHub Actions runs
//!   dispatched, and model calls. A run that would go over the check budget
//!   stops, `LimitReached`; a plan that would go over the model budget is
//!   made from the policy alone, which costs nothing.
//!
//! A repository is the workspace: it's what a person connects, and what its
//! runs, policy and budgets belong to.

use serde::{Deserialize, Serialize};
use stackspan_core::dispatch::{Job, JobStatus};

use crate::AppState;
use crate::store::{RunState, Slot, StoreError, StoredRun};

/// The server's caps, from the environment (see `.env.example`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ServerLimits {
    pub max_active_runs: u32,
    pub max_execution_minutes: u32,
    pub max_retries_per_check: u32,
    pub checks_per_day: u32,
    pub model_calls_per_day: u32,
}

impl Default for ServerLimits {
    fn default() -> Self {
        Self {
            max_active_runs: 2,
            max_execution_minutes: 60,
            max_retries_per_check: 3,
            checks_per_day: 60,
            model_calls_per_day: 25,
        }
    }
}

impl ServerLimits {
    /// Each `STACKSPAN_*` variable overrides its default. One that isn't a
    /// whole number from 1 to 10,000 keeps the default, and the log says so.
    pub fn from_env() -> Self {
        let mut limits = Self::default();
        let fields: [(&str, &mut u32); 5] = [
            ("STACKSPAN_MAX_ACTIVE_RUNS", &mut limits.max_active_runs),
            (
                "STACKSPAN_MAX_EXECUTION_MINUTES",
                &mut limits.max_execution_minutes,
            ),
            (
                "STACKSPAN_MAX_RETRIES_PER_CHECK",
                &mut limits.max_retries_per_check,
            ),
            ("STACKSPAN_CHECKS_PER_DAY", &mut limits.checks_per_day),
            (
                "STACKSPAN_MODEL_CALLS_PER_DAY",
                &mut limits.model_calls_per_day,
            ),
        ];
        for (name, field) in fields {
            let Ok(value) = std::env::var(name) else {
                continue;
            };
            match value.trim().parse::<u32>() {
                Ok(n) if (1..=10_000).contains(&n) => *field = n,
                // Retries may be switched off entirely.
                Ok(0) if name == "STACKSPAN_MAX_RETRIES_PER_CHECK" => *field = 0,
                _ => eprintln!("{name} must be a whole number from 1 to 10000; using {field}"),
            }
        }
        limits
    }
}

/// Why a planned run hasn't started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub reason: String,
    /// Seconds since 1970, when it started waiting.
    pub since: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    ExecutionTime,
    ChecksPerDay,
}

/// The limit that stopped a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitHit {
    pub kind: LimitKind,
    pub limit: u32,
    pub used: u32,
    pub message: String,
    /// Seconds since 1970.
    pub at: u64,
}

const DAY: u64 = 24 * 60 * 60;

/// A slot taken by a run that then never started is released after this.
const SLOT_LEASE_SECONDS: u64 = 5 * 60;

pub fn is_active(status: RunState) -> bool {
    matches!(status, RunState::Dispatching | RunState::Executing)
}

fn today(now: u64) -> u64 {
    now - now % DAY
}

/// GitHub Actions runs dispatched for the repository today: every job
/// GitHub accepted, whatever it went on to do.
pub fn checks_today(runs: &[StoredRun], now: u64) -> u32 {
    let since = today(now);
    let accepted =
        |job: &&Job| job.dispatched_at >= since && job.status != JobStatus::DispatchFailed;
    runs.iter()
        .map(|run| run.jobs.iter().filter(accepted).count() as u32)
        .sum()
}

/// Model calls spent planning the repository's runs that arrived today.
pub fn model_calls_today(runs: &[StoredRun], now: u64) -> u32 {
    let since = today(now);
    runs.iter()
        .filter(|run| run.created_at >= since)
        .filter_map(|run| run.plan.as_ref())
        .map(|plan| plan.model_calls)
        .sum()
}

/// The run's time limit in minutes: the policy's or the server's, the lower.
pub fn execution_minutes(policy_minutes: u32, server: &ServerLimits) -> u32 {
    policy_minutes.min(server.max_execution_minutes)
}

/// When the run started its first check, in seconds since 1970.
fn started_at(run: &StoredRun) -> Option<u64> {
    run.jobs.iter().map(|job| job.dispatched_at).min()
}

/// The execution-time hit, when the run has been running longer than
/// `minutes` allow.
pub fn out_of_time(run: &StoredRun, minutes: u32, now: u64) -> Option<LimitHit> {
    let elapsed = now.saturating_sub(started_at(run)?);
    if elapsed <= u64::from(minutes) * 60 {
        return None;
    }
    Some(LimitHit {
        kind: LimitKind::ExecutionTime,
        limit: minutes,
        used: (elapsed / 60) as u32,
        message: format!(
            "This run passed its {minutes}-minute time limit, so it stopped. Checks still \
             running in GitHub Actions finish there, but their results won't count. Push \
             again to start a new run."
        ),
        at: now,
    })
}

/// The daily check budget's hit, when starting `starting` more checks would
/// go over it.
pub fn over_check_budget(
    used: u32,
    starting: u32,
    server: &ServerLimits,
    now: u64,
) -> Option<LimitHit> {
    let limit = server.checks_per_day;
    if used + starting <= limit {
        return None;
    }
    Some(LimitHit {
        kind: LimitKind::ChecksPerDay,
        limit,
        used,
        message: format!(
            "This repository has started {used} of its {limit} GitHub Actions runs for today \
             (UTC), and this run needs {starting} more, so it stopped. The budget resets at \
             midnight UTC."
        ),
        at: now,
    })
}

pub enum Admission {
    Admitted,
    Wait(Waiting),
}

/// Takes one of the repository's concurrency slots for `run_id`, or says
/// why it must wait.
///
/// The slots are one record saved with compare-and-swap, so two runs can't
/// both take the last slot. Before counting, a slot is dropped when its run
/// isn't running any more (finished, superseded) or took it and never
/// started, so a run that crashed can't hold one forever. Runs that are
/// running without a slot (started before slots existed) count too.
pub async fn acquire(
    state: &AppState,
    repository_id: u64,
    run_id: &str,
    now: u64,
) -> Result<Admission, StoreError> {
    let max = state.limits.max_active_runs as usize;
    for _ in 0..5 {
        let mut slots = state.store.slots(repository_id).await?;
        let runs = state.store.runs(repository_id).await?;
        let status = |id: &str| runs.iter().find(|r| r.id == id).map(|r| r.status);
        slots.held.retain(|slot| match status(&slot.run_id) {
            Some(s) if is_active(s) => true,
            Some(RunState::Planned) => now.saturating_sub(slot.at) < SLOT_LEASE_SECONDS,
            _ => false,
        });
        if slots.held.iter().any(|slot| slot.run_id == run_id) {
            return Ok(Admission::Admitted);
        }
        let unslotted = runs
            .iter()
            .filter(|r| is_active(r.status) && r.id != run_id)
            .filter(|r| !slots.held.iter().any(|slot| slot.run_id == r.id))
            .count();
        let busy = slots.held.len() + unslotted;
        if busy >= max {
            let runs = if max == 1 { "run" } else { "runs" };
            return Ok(Admission::Wait(Waiting {
                reason: format!(
                    "This repository already has {busy} {runs} in progress, its limit is {max}."
                ),
                since: now,
            }));
        }
        slots.held.push(Slot {
            run_id: run_id.to_string(),
            at: now,
        });
        if state.store.save_slots(repository_id, &slots).await? {
            return Ok(Admission::Admitted);
        }
    }
    // Five others saved in between: very busy. Waiting is the safe answer.
    Ok(Admission::Wait(Waiting {
        reason: "Other runs were starting at the same moment.".into(),
        since: now,
    }))
}

/// Starts the repository's longest-waiting run, if any, now that a slot may
/// have freed. It goes through the queue, so it never runs inside the
/// caller's work.
pub fn start_next(
    state: &AppState,
    repository_id: u64,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
    // Boxed with a named type: the queued task can lead back here, and an
    // `async fn` would make that a future type containing itself.
    Box::pin(async move {
        let Ok(runs) = state.store.runs(repository_id).await else {
            return;
        };
        let next = runs
            .iter()
            .filter(|r| r.status == RunState::Planned && r.waiting.is_some())
            .min_by(|a, b| a.id.cmp(&b.id));
        if let Some(run) = next {
            let task = crate::queue::Task::Advance {
                repository_id,
                run_id: run.id.clone(),
            };
            let dedup = format!("start-next-{}-{}", run.id, crate::dispatcher::now());
            state.enqueue(task, &dedup).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(at: u64, status: JobStatus) -> Job {
        Job {
            node_id: "build".into(),
            attempt: 1,
            workflow: "stackspan-ci.yml".into(),
            status,
            workflow_run_id: None,
            html_url: None,
            dispatched_at: at,
            error: None,
            evidence: None,
            failure: None,
        }
    }

    #[test]
    fn only_todays_accepted_checks_count_against_the_budget() {
        let now = 10 * DAY + 3600;
        let mut run: StoredRun = serde_json::from_value(serde_json::json!({
            "id": "1700000000000-abcdef0", "repository_id": 1, "repository": "o/r",
            "number": 1, "title": "t", "head_sha": "a", "head_ref": "b", "sender": "s",
            "trigger": "opened", "status": "executing", "created_at": now,
            "superseded_by": null
        }))
        .unwrap();
        run.jobs = vec![
            job(now - 7200, JobStatus::Succeeded),
            job(now - 60, JobStatus::Dispatched),
            job(now - 30, JobStatus::DispatchFailed),
        ];
        assert_eq!(checks_today(std::slice::from_ref(&run), now), 1);

        let server = ServerLimits {
            checks_per_day: 3,
            ..Default::default()
        };
        assert!(over_check_budget(1, 2, &server, now).is_none());
        let hit = over_check_budget(2, 2, &server, now).unwrap();
        assert_eq!(
            (hit.kind, hit.limit, hit.used),
            (LimitKind::ChecksPerDay, 3, 2)
        );
    }

    #[test]
    fn the_lower_time_limit_applies_from_the_first_check() {
        let server = ServerLimits {
            max_execution_minutes: 30,
            ..Default::default()
        };
        assert_eq!(execution_minutes(45, &server), 30);
        assert_eq!(execution_minutes(10, &server), 10);

        let mut run: StoredRun = serde_json::from_value(serde_json::json!({
            "id": "1700000000000-abcdef0", "repository_id": 1, "repository": "o/r",
            "number": 1, "title": "t", "head_sha": "a", "head_ref": "b", "sender": "s",
            "trigger": "opened", "status": "executing", "created_at": 0,
            "superseded_by": null
        }))
        .unwrap();
        assert!(
            out_of_time(&run, 10, 10_000).is_none(),
            "nothing started yet"
        );
        run.jobs = vec![
            job(1000, JobStatus::Succeeded),
            job(1500, JobStatus::Dispatched),
        ];
        assert!(out_of_time(&run, 10, 1600).is_none());
        let hit = out_of_time(&run, 10, 1000 + 601).unwrap();
        assert_eq!((hit.kind, hit.used), (LimitKind::ExecutionTime, 10));
    }
}
