//! Failure handling (PRD FR-10): what kind of failure a finished check had,
//! read from GitHub's own record, and whether Stackspan may run it again.
//!
//! Only infrastructure failures retry on their own, and only within the
//! policy's `max_transient_retries_per_node`. A failed check is the pull
//! request's to fix. A configuration problem is a person's to fix, after
//! which they can retry it. A result that isn't the run Stackspan dispatched
//! is never retried: something outside Stackspan touched it.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureClass {
    /// The runner, the network or GitHub: setting up, checking out,
    /// installing, uploading, a timeout or a cancellation Stackspan didn't
    /// ask for. Retrying may well pass.
    Infrastructure,
    /// The workflow or its setup: inputs, repository variables, the fixture,
    /// cloud credentials, the preview deployment. A person fixes it, then
    /// retries.
    Configuration,
    /// The check itself failed: the build, tests, the scan, the migration,
    /// the preview's health. Fixed by a new commit.
    CheckFailed,
    /// The result isn't the run Stackspan dispatched, or GitHub's answer
    /// isn't a result. Never retried.
    Integrity,
}

/// What failed, and what happens next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub class: FailureClass,
    /// The workflow step that failed, as GitHub names it.
    pub step: Option<String>,
    /// Another attempt should start: an automatic retry within the policy's
    /// limit, or one a person asked for.
    pub retry: bool,
    /// A person asked for the retry.
    #[serde(default)]
    pub retried_by: Option<String>,
}

/// Steps that only prepare or report: their failure is the environment's.
const INFRASTRUCTURE_STEPS: &[&str] = &[
    "Set up job",
    "Check out the commit",
    "Check out the fixtures from the default branch",
    "Set up Node.js",
    "Install dependencies",
    "Package build output",
    "Upload build artifact",
    "Record artifact identity",
    "Write evidence summary",
    "Upload evidence summary",
    "Complete job",
];

/// Steps that depend on how the repository and its cloud are set up.
const CONFIGURATION_STEPS: &[&str] = &[
    "Validate inputs",
    "Validate inputs and configuration",
    "Load the fixture",
    "Point the preview branch at the commit",
    "Get short-lived AWS credentials",
    "Deploy the commit",
    "Confirm the deployment matches the commit",
];

/// The class of a run GitHub concluded `failure`, from its first failed
/// step. An unknown step is the check's own: it is never retried on its own.
pub fn classify_step(step: Option<&str>) -> FailureClass {
    match step {
        // The job failed with every step fine: the runner went away.
        None => FailureClass::Infrastructure,
        Some(step) if step.starts_with("Post ") => FailureClass::Infrastructure,
        Some(step) if INFRASTRUCTURE_STEPS.contains(&step) => FailureClass::Infrastructure,
        Some(step) if CONFIGURATION_STEPS.contains(&step) => FailureClass::Configuration,
        Some(_) => FailureClass::CheckFailed,
    }
}

/// The class for GitHub's conclusion when no step decides it.
pub fn classify_conclusion(conclusion: Option<&str>) -> FailureClass {
    match conclusion {
        Some("timed_out" | "cancelled") => FailureClass::Infrastructure,
        Some("startup_failure") => FailureClass::Configuration,
        Some("failure") => FailureClass::CheckFailed,
        _ => FailureClass::Integrity,
    }
}

/// Whether attempt `attempt` of a node may be followed by an automatic retry
/// under a limit of `max_retries` retries per node.
pub fn retries_automatically(class: FailureClass, attempt: u32, max_retries: u32) -> bool {
    class == FailureClass::Infrastructure && attempt <= max_retries
}

/// Whether a person may ask for another attempt.
pub fn retryable_by_hand(class: FailureClass) -> bool {
    matches!(
        class,
        FailureClass::Infrastructure | FailureClass::Configuration
    )
}

/// Most attempts of one node, however they were asked for. The workflows
/// accept attempts 1 to 10.
pub const MAX_ATTEMPTS: u32 = 10;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_failed_step_says_whose_problem_it_is() {
        assert_eq!(
            classify_step(Some("Install dependencies")),
            FailureClass::Infrastructure
        );
        assert_eq!(
            classify_step(Some("Post Get short-lived AWS credentials")),
            FailureClass::Infrastructure
        );
        assert_eq!(
            classify_step(Some("Deploy the commit")),
            FailureClass::Configuration
        );
        assert_eq!(classify_step(Some("Unit tests")), FailureClass::CheckFailed);
        assert_eq!(
            classify_step(Some("Check preview health")),
            FailureClass::CheckFailed
        );
        // A step Stackspan doesn't know: treated as the check's own.
        assert_eq!(classify_step(Some("Lint")), FailureClass::CheckFailed);
        assert_eq!(classify_step(None), FailureClass::Infrastructure);
    }

    #[test]
    fn conclusions_without_a_step() {
        assert_eq!(
            classify_conclusion(Some("timed_out")),
            FailureClass::Infrastructure
        );
        assert_eq!(
            classify_conclusion(Some("startup_failure")),
            FailureClass::Configuration
        );
        assert_eq!(
            classify_conclusion(Some("action_required")),
            FailureClass::Integrity
        );
        assert_eq!(classify_conclusion(None), FailureClass::Integrity);
    }

    #[test]
    fn only_infrastructure_retries_on_its_own_within_the_limit() {
        use FailureClass::*;
        assert!(retries_automatically(Infrastructure, 1, 1));
        assert!(!retries_automatically(Infrastructure, 2, 1));
        assert!(!retries_automatically(Infrastructure, 1, 0));
        assert!(!retries_automatically(Configuration, 1, 3));
        assert!(!retries_automatically(CheckFailed, 1, 3));
        assert!(retryable_by_hand(Configuration) && !retryable_by_hand(Integrity));
        assert!(!retryable_by_hand(CheckFailed));
    }
}
