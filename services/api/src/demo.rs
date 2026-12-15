//! The public demo (FR-16): three prepared pull requests in a disposable
//! sandbox repository that anyone may launch or inspect without a GitHub
//! account.
//!
//! A launch runs the scenario's pull request again through the real
//! pipeline, with the server's own installation on the sandbox. Visitors
//! choose a scenario, never a repository, a commit or any input. A scenario
//! runs once at a time, launches per UTC day are capped, and every
//! operational limit (limits.rs) applies as to any run.
//!
//! What visitors see is sanitized ([`public`]): no installation id, no
//! dispatch claim, no decision note, and people appear as roles, not GitHub
//! logins.

use serde::Serialize;
use stackspan_github::GitHubError;

use crate::AppState;
use crate::store::{RunState, StoreError, StoredRun};
use crate::webhook::PullRequestEvent;

/// From the environment: `STACKSPAN_DEMO_REPOSITORY`,
/// `STACKSPAN_DEMO_REPOSITORY_ID` and `STACKSPAN_DEMO_PULLS` (`a:4,b:5,c:6`),
/// or no demo. `STACKSPAN_DEMO_INSTALLATION_ID` is optional: without it,
/// each launch asks GitHub for the app's installation on the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoConfig {
    pub repository: String,
    pub repository_id: u64,
    /// 0: find it at each launch.
    pub installation_id: u64,
    pub scenarios: Vec<(String, u64)>,
    pub launches_per_day: u32,
}

/// The sender recorded on a launched run.
pub const VISITOR: &str = "demo-visitor";

impl DemoConfig {
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let repository = var("STACKSPAN_DEMO_REPOSITORY")?;
        let number = |name: &str| var(name).and_then(|v| v.trim().parse::<u64>().ok());
        let Some(repository_id) = number("STACKSPAN_DEMO_REPOSITORY_ID") else {
            eprintln!("demo: STACKSPAN_DEMO_REPOSITORY_ID must be a number; the demo is off");
            return None;
        };
        let installation_id = number("STACKSPAN_DEMO_INSTALLATION_ID").unwrap_or(0);
        let scenarios = parse_pulls(&var("STACKSPAN_DEMO_PULLS")?);
        if scenarios.is_empty() {
            eprintln!("demo: STACKSPAN_DEMO_PULLS must look like a:4,b:5,c:6; the demo is off");
            return None;
        }
        let launches_per_day = number("STACKSPAN_DEMO_LAUNCHES_PER_DAY")
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(12);
        println!(
            "demo: {} scenarios on {repository}, {launches_per_day} launches a day",
            scenarios.len()
        );
        Some(Self {
            repository,
            repository_id,
            installation_id,
            scenarios,
            launches_per_day,
        })
    }

    pub fn pull(&self, scenario: &str) -> Option<u64> {
        self.scenarios
            .iter()
            .find(|(id, _)| id == scenario)
            .map(|(_, n)| *n)
    }
}

/// `a:4,b:5` → [("a", 4), ("b", 5)]. Ids are one lowercase letter.
fn parse_pulls(text: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for part in text.split(',') {
        let Some((id, n)) = part.trim().split_once(':') else {
            return Vec::new();
        };
        let id = id.trim();
        let valid = id.len() == 1 && id.chars().all(|c| c.is_ascii_lowercase());
        match n.trim().parse::<u64>() {
            Ok(n) if valid && n > 0 && !out.iter().any(|(seen, _)| seen == id) => {
                out.push((id.to_string(), n))
            }
            _ => return Vec::new(),
        }
    }
    out
}

/// Whether a run is still going: a scenario launches again only after.
pub fn in_progress(status: RunState) -> bool {
    matches!(
        status,
        RunState::Queued
            | RunState::Analyzed
            | RunState::Planned
            | RunState::Dispatching
            | RunState::Executing
    )
}

/// The run as a visitor may see it.
pub fn public(mut run: StoredRun) -> StoredRun {
    let role = |login: &str| {
        if login == VISITOR {
            "demo visitor".to_string()
        } else {
            "maintainer".to_string()
        }
    };
    run.installation_id = 0;
    run.dispatch_claim = None;
    run.sender = role(&run.sender);
    for event in &mut run.events {
        if let Some(actor) = &event.actor {
            event.actor = Some(role(actor));
        }
    }
    for job in &mut run.jobs {
        if let Some(failure) = &mut job.failure
            && failure.retried_by.is_some()
        {
            failure.retried_by = Some("maintainer".into());
        }
    }
    if let Some(decision) = &mut run.decision {
        decision.by = "maintainer".into();
        decision.note = None;
        // Where the evidence bucket keeps it is the operator's business.
        decision.archive = None;
    }
    run
}

/// Launches today (UTC), counted from the runs they made.
pub fn launches_today(runs: &[StoredRun], now: u64) -> u32 {
    let since = now - now % 86_400;
    runs.iter()
        .filter(|r| r.sender == VISITOR && r.created_at >= since)
        .count() as u32
}

/// The scenario's newest run.
pub fn latest(runs: &[StoredRun], pull: u64) -> Option<&StoredRun> {
    runs.iter()
        .filter(|r| r.number == pull)
        .max_by(|a, b| a.id.cmp(&b.id))
}

#[derive(Debug)]
pub enum LaunchRefusal {
    Off,
    UnknownScenario,
    /// The scenario's run is still going: watch that one.
    Running(String),
    Budget(u32),
    GitHub(String),
    Storage,
}

impl From<StoreError> for LaunchRefusal {
    fn from(_: StoreError) -> Self {
        Self::Storage
    }
}

#[derive(Serialize)]
pub struct Launched {
    pub run: StoredRun,
    pub progress: &'static str,
}

/// Runs the scenario's pull request again, at its current head.
pub async fn launch(state: &AppState, scenario: &str) -> Result<Launched, LaunchRefusal> {
    let demo = state.demo.as_ref().ok_or(LaunchRefusal::Off)?;
    let github = state.github.as_ref().ok_or(LaunchRefusal::Off)?;
    let pull = demo.pull(scenario).ok_or(LaunchRefusal::UnknownScenario)?;
    let now = crate::dispatcher::now();
    let runs = state.store.runs(demo.repository_id).await?;
    if let Some(run) = latest(&runs, pull).filter(|r| in_progress(r.status)) {
        return Err(LaunchRefusal::Running(run.id.clone()));
    }
    if launches_today(&runs, now) >= demo.launches_per_day {
        return Err(LaunchRefusal::Budget(demo.launches_per_day));
    }

    let explain = |err: GitHubError| {
        LaunchRefusal::GitHub(format!("GitHub didn't answer as expected ({err})."))
    };
    let installation_id = if demo.installation_id != 0 {
        demo.installation_id
    } else {
        match github
            .client
            .repository_installation(&github.config, &demo.repository)
            .await
        {
            Ok(id) => id,
            Err(GitHubError::Api { status: 404, .. }) => {
                return Err(LaunchRefusal::GitHub(
                    "The GitHub App isn't installed on the sandbox repository.".into(),
                ));
            }
            Err(err) => return Err(explain(err)),
        }
    };
    let token = github
        .client
        .pull_request_token(&github.config, installation_id, demo.repository_id)
        .await
        .map_err(explain)?;
    let head = github
        .client
        .pull_request_head(&token, &demo.repository, pull)
        .await
        .map_err(explain)?;
    if !head.open {
        return Err(LaunchRefusal::GitHub(
            "The scenario's pull request is closed in the sandbox.".into(),
        ));
    }
    let event = PullRequestEvent {
        repository_id: demo.repository_id,
        repository: demo.repository.clone(),
        number: pull,
        action: "demo".into(),
        title: head.title,
        head_sha: head.sha,
        head_ref: head.head_ref,
        sender: VISITOR.into(),
        installation_id,
        default_branch: if head.base_ref.is_empty() {
            "main".into()
        } else {
            head.base_ref
        },
        before_sha: None,
        rerun: true,
    };
    let received = state.store.record_pull_request(event).await?;
    let progress =
        crate::routes::webhooks::start_run(state, &received, &format!("demo-{}", received.run_id))
            .await;
    let run = state
        .store
        .run(demo.repository_id, &received.run_id)
        .await?
        .ok_or(LaunchRefusal::Storage)?;
    Ok(Launched {
        run: public(run),
        progress,
    })
}

/// Reads results from GitHub for a demo run that's executing, at most every
/// 15 seconds per run, so visitors polling a page see it finish even where
/// GitHub's webhooks don't reach the API.
pub async fn refresh(state: &AppState, run: StoredRun) -> StoredRun {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock, PoisonError};
    static LAST: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();

    if run.status != RunState::Executing {
        return run;
    }
    let now = crate::dispatcher::now();
    {
        let mut last = LAST
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if last
            .get(&run.id)
            .is_some_and(|at| now.saturating_sub(*at) < 15)
        {
            return run;
        }
        last.retain(|_, at| now.saturating_sub(*at) < 3600);
        last.insert(run.id.clone(), now);
    }
    match crate::collector::collect(state, run.repository_id, &run.id, None).await {
        Ok(Some(updated)) => updated,
        _ => run,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_well_formed_scenario_lists_count() {
        assert_eq!(
            parse_pulls("a:4, b:5,c:6"),
            [("a".into(), 4), ("b".into(), 5), ("c".into(), 6)]
        );
        for bad in ["a:4,a:5", "ab:4", "A:4", "a:0", "a4", "a:x", ""] {
            assert!(parse_pulls(bad).is_empty(), "{bad}");
        }
    }
}
