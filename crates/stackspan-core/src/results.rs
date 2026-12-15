//! Result collection (PRD FR-08): turns what GitHub's API says about a
//! dispatched workflow run into a job outcome and its evidence.
//!
//! Only provider data counts. The workflow also uploads an evidence summary,
//! but it is written on the runner where the pull request's code just ran, so
//! it can't decide whether a check passed. A result that is missing,
//! inconsistent with what Stackspan dispatched, or re-run by hand in GitHub is
//! inconclusive: it can never satisfy a gate.

use serde::{Deserialize, Serialize};

use crate::dispatch::{Job, JobStatus, latest, ready};
use crate::failure::{FailureClass, classify_conclusion};
use crate::plan::CompiledPlan;

/// A workflow run as GitHub's API reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedRun {
    pub id: u64,
    pub repository_id: u64,
    pub event: String,
    /// The workflow file, e.g. `.github/workflows/stackspan-ci.yml`.
    pub path: String,
    pub head_branch: Option<String>,
    /// The commit the workflow definition came from (the default branch's).
    pub head_sha: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub run_attempt: u32,
    pub html_url: String,
}

/// An artifact of a workflow run, as GitHub's API reported it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRef {
    pub id: u64,
    pub name: String,
    /// `sha256:…`, computed by GitHub when the artifact was uploaded.
    pub digest: Option<String>,
    pub size_in_bytes: u64,
    pub expired: bool,
}

/// What a finished job's result rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// GitHub's conclusion: success, failure, cancelled, timed_out, …
    pub conclusion: Option<String>,
    /// The default-branch commit the workflow definition ran from.
    pub workflow_sha: String,
    pub run_attempt: u32,
    /// Artifact identities; for a build, the built output.
    pub artifacts: Vec<ArtifactRef>,
    /// Seconds since 1970, when Stackspan read the result.
    pub collected_at: u64,
    /// Columns the migration check saw disappear (`table.column`), from the
    /// job's own report. Written where the pull request's code ran, so it can
    /// only add checks (FR-09), never pass one.
    #[serde(default)]
    pub dropped_columns: Vec<String>,
    /// The Amplify job `deploy_preview` started, from its own report. The
    /// preview workflow never runs the pull request's code, and
    /// `preview_health` checks with Amplify that this job deployed the run's
    /// commit, so a wrong number fails that check instead of passing it.
    #[serde(default)]
    pub deployment_id: Option<String>,
}

/// What to do with a dispatched job after reading its workflow run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// GitHub hasn't finished it.
    Pending,
    /// Finished. `note` says why a result doesn't count, or what failed;
    /// `class` what kind of failure (FR-10). A `CheckFailed` class from a
    /// `failure` conclusion is a first guess: the failed step decides.
    Finished {
        status: JobStatus,
        evidence: Evidence,
        note: Option<String>,
        class: Option<FailureClass>,
    },
}

/// The evidence summary every Stackspan workflow job uploads.
pub fn evidence_artifact(node_id: &str, attempt: u32) -> String {
    format!("stackspan-evidence-{node_id}-{attempt}")
}

/// Reads `details.dropped_columns` from a job's evidence summary. Anything
/// malformed reads as nothing: the report can only ever add work, so a bad
/// one is ignored rather than trusted. At most 20 names, each `table.column`
/// in plain identifiers.
pub fn reported_dropped_columns(summary: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(summary) else {
        return Vec::new();
    };
    let ident = |s: &str| {
        (1..=63).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !s.as_bytes()[0].is_ascii_digit()
    };
    value["details"]["dropped_columns"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(|n| n.as_str())
                .filter(|n| n.split_once('.').is_some_and(|(t, c)| ident(t) && ident(c)))
                .take(20)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Reads `deployment_id` from the preview deployment's evidence summary:
/// 1 to 20 digits, as the workflow's input requires. Anything else is `None`.
pub fn reported_deployment_id(summary: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<serde_json::Value>(summary).ok()?;
    let id = value["deployment_id"].as_str()?;
    ((1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

/// The build's output artifact, as the workflow names it.
pub fn build_artifact(sha: &str) -> String {
    format!("build-{sha}")
}

/// Judges one job from its workflow run and artifacts. `repository_id`,
/// `base_ref` and `sha` are the run's: what Stackspan dispatched.
pub fn judge(
    job: &Job,
    repository_id: u64,
    base_ref: &str,
    sha: &str,
    run: &ObservedRun,
    artifacts: &[ArtifactRef],
    now: u64,
) -> Outcome {
    let evidence = Evidence {
        conclusion: run.conclusion.clone(),
        workflow_sha: run.head_sha.clone(),
        run_attempt: run.run_attempt,
        artifacts: artifacts.to_vec(),
        collected_at: now,
        dropped_columns: Vec::new(),
        deployment_id: None,
    };
    let inconclusive = |why: String| Outcome::Finished {
        status: JobStatus::Inconclusive,
        evidence: evidence.clone(),
        note: Some(why),
        class: Some(FailureClass::Integrity),
    };

    // Is this the run Stackspan started? Checked before its state: a mismatch
    // is never going to become a result.
    if job.workflow_run_id != Some(run.id) || run.repository_id != repository_id {
        return inconclusive(
            "GitHub returned a different workflow run than the one dispatched.".into(),
        );
    }
    if run.event != "workflow_dispatch" {
        return inconclusive(format!(
            "The workflow run came from a {} event, not Stackspan's dispatch.",
            run.event
        ));
    }
    let file = run.path.split('@').next().unwrap_or_default();
    if file != format!(".github/workflows/{}", job.workflow) {
        return inconclusive(format!(
            "The workflow run used {file}, not {}.",
            job.workflow
        ));
    }
    if run.head_branch.as_deref() != Some(base_ref) {
        return inconclusive(format!(
            "The workflow ran from {}, not the default branch {base_ref}.",
            run.head_branch.as_deref().unwrap_or("an unknown branch")
        ));
    }
    if run.status != "completed" {
        return Outcome::Pending;
    }
    if run.run_attempt != 1 {
        return inconclusive(format!(
            "The workflow run was re-run in GitHub (attempt {}). Only the attempt Stackspan dispatched counts; retry from Stackspan instead.",
            run.run_attempt
        ));
    }

    match run.conclusion.as_deref() {
        Some("success") => {
            if job.node_id == "build" {
                let name = build_artifact(sha);
                let built = artifacts
                    .iter()
                    .any(|a| a.name == name && !a.expired && a.digest.is_some());
                if !built {
                    return inconclusive(format!(
                        "The build passed, but its artifact {name} with a digest isn't on the workflow run."
                    ));
                }
            }
            Outcome::Finished {
                status: JobStatus::Succeeded,
                evidence,
                note: None,
                class: None,
            }
        }
        Some(c @ ("failure" | "timed_out" | "startup_failure")) => Outcome::Finished {
            status: JobStatus::Failed,
            class: Some(classify_conclusion(Some(c))),
            note: Some(match c {
                "timed_out" => "The workflow run timed out.".into(),
                "startup_failure" => {
                    "The workflow couldn't start. Check the workflow file on the default branch."
                        .into()
                }
                _ => "The check failed. Open the workflow run for its logs.".into(),
            }),
            evidence,
        },
        Some("cancelled") => Outcome::Finished {
            status: JobStatus::Inconclusive,
            evidence,
            note: Some("The workflow run was cancelled before it finished. Stackspan never cancels its own checks.".into()),
            class: Some(FailureClass::Infrastructure),
        },
        Some(other) => inconclusive(format!(
            "GitHub's conclusion was “{other}”, which isn't a result."
        )),
        None => inconclusive("GitHub finished the run without a conclusion.".into()),
    }
}

/// Where a run's checks stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// Something is running or can start.
    Running,
    /// Every planned check succeeded.
    Passed,
    /// Nothing more can run, and some check didn't succeed.
    Stopped,
}

pub fn progress(plan: &CompiledPlan, jobs: &[Job]) -> Progress {
    let latest = latest(jobs);
    if latest.values().any(|j| j.status == JobStatus::Dispatched) || !ready(plan, jobs).is_empty() {
        return Progress::Running;
    }
    let all_passed = plan.nodes.iter().all(|n| {
        latest
            .get(n.id.as_str())
            .is_some_and(|j| j.status == JobStatus::Succeeded)
    });
    if all_passed {
        Progress::Passed
    } else {
        Progress::Stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn job(node: &str) -> Job {
        Job {
            node_id: node.into(),
            attempt: 1,
            workflow: "stackspan-ci.yml".into(),
            status: JobStatus::Dispatched,
            workflow_run_id: Some(9),
            html_url: None,
            dispatched_at: 0,
            error: None,
            evidence: None,
            failure: None,
        }
    }

    fn run(conclusion: &str) -> ObservedRun {
        ObservedRun {
            id: 9,
            repository_id: 7,
            event: "workflow_dispatch".into(),
            path: ".github/workflows/stackspan-ci.yml".into(),
            head_branch: Some("main".into()),
            head_sha: "f".repeat(40),
            status: "completed".into(),
            conclusion: Some(conclusion.into()),
            run_attempt: 1,
            html_url: "https://github.com/o/r/actions/runs/9".into(),
        }
    }

    fn status(outcome: Outcome) -> JobStatus {
        match outcome {
            Outcome::Finished { status, .. } => status,
            Outcome::Pending => panic!("expected a result"),
        }
    }

    fn artifact(name: &str) -> ArtifactRef {
        ArtifactRef {
            id: 1,
            name: name.into(),
            digest: Some("sha256:abc".into()),
            size_in_bytes: 10,
            expired: false,
        }
    }

    #[test]
    fn conclusions_map_to_results() {
        let judge =
            |job: &Job, run: &ObservedRun, a: &[ArtifactRef]| judge(job, 7, "main", SHA, run, a, 1);
        assert_eq!(
            status(judge(&job("unit_tests"), &run("success"), &[])),
            JobStatus::Succeeded
        );
        assert_eq!(
            status(judge(&job("unit_tests"), &run("failure"), &[])),
            JobStatus::Failed
        );
        assert_eq!(
            status(judge(&job("unit_tests"), &run("timed_out"), &[])),
            JobStatus::Failed
        );
        assert_eq!(
            status(judge(&job("unit_tests"), &run("cancelled"), &[])),
            JobStatus::Inconclusive
        );
        let mut running = run("success");
        running.status = "in_progress".into();
        running.conclusion = None;
        assert_eq!(judge(&job("unit_tests"), &running, &[]), Outcome::Pending);
    }

    #[test]
    fn a_build_needs_its_artifact() {
        let build = job("build");
        let ok = |a: &[ArtifactRef]| status(judge(&build, 7, "main", SHA, &run("success"), a, 1));
        assert_eq!(ok(&[]), JobStatus::Inconclusive);
        assert_eq!(ok(&[artifact("build-other")]), JobStatus::Inconclusive);
        assert_eq!(ok(&[artifact(&build_artifact(SHA))]), JobStatus::Succeeded);
        let mut expired = artifact(&build_artifact(SHA));
        expired.expired = true;
        assert_eq!(ok(&[expired]), JobStatus::Inconclusive);
    }

    #[test]
    fn results_that_arent_ours_dont_count() {
        let unit = job("unit_tests");
        let check = |r: ObservedRun| status(judge(&unit, 7, "main", SHA, &r, &[], 1));
        let mut r = run("success");
        r.run_attempt = 2;
        assert_eq!(check(r), JobStatus::Inconclusive, "re-run by hand");
        let mut r = run("success");
        r.head_branch = Some("feature".into());
        assert_eq!(check(r), JobStatus::Inconclusive, "workflow from a branch");
        let mut r = run("success");
        r.path = ".github/workflows/other.yml".into();
        assert_eq!(check(r), JobStatus::Inconclusive, "another workflow");
        let mut r = run("success");
        r.event = "push".into();
        assert_eq!(check(r), JobStatus::Inconclusive, "not dispatched");
        let mut r = run("success");
        r.id = 10;
        assert_eq!(check(r), JobStatus::Inconclusive, "another run");
        let mut r = run("success");
        r.repository_id = 8;
        assert_eq!(check(r), JobStatus::Inconclusive, "another repository");
        // A mismatch counts even before the run finishes.
        let mut r = run("success");
        r.status = "queued".into();
        r.head_branch = Some("feature".into());
        assert_eq!(check(r), JobStatus::Inconclusive);
    }

    #[test]
    fn progress_follows_the_graph() {
        use crate::plan::{PlanContext, compile};
        use crate::release_policy::PolicyDocument;
        let policy = PolicyDocument::starter();
        let plan = compile(
            &PlanContext {
                policy: &policy,
                policy_version: None,
                triggered: &[],
                revision: 1,
            },
            None,
            "policy",
        );
        let done = |node: &str, s: JobStatus| Job {
            status: s,
            ..job(node)
        };
        assert_eq!(progress(&plan, &[]), Progress::Running);
        let all: Vec<Job> = plan
            .nodes
            .iter()
            .map(|n| done(&n.id, JobStatus::Succeeded))
            .collect();
        assert_eq!(progress(&plan, &all), Progress::Passed);
        // A failed scan blocks everything after it once nothing else runs.
        let mut stopped: Vec<Job> = all
            .iter()
            .filter(|j| j.node_id == "build" || j.node_id == "unit_tests")
            .cloned()
            .collect();
        stopped.push(done("dependency_scan", JobStatus::Failed));
        assert_eq!(progress(&plan, &stopped), Progress::Stopped);
        stopped.push(done("unit_tests", JobStatus::Dispatched));
        // (a later attempt of unit_tests is still running)
        stopped.last_mut().unwrap().attempt = 2;
        assert_eq!(progress(&plan, &stopped), Progress::Running);
    }

    #[test]
    fn only_a_plain_number_is_read_as_the_deployment() {
        let read = |s: &str| reported_deployment_id(s.as_bytes());
        assert_eq!(read(r#"{"deployment_id":"7"}"#).as_deref(), Some("7"));
        for bad in [
            r#"{"deployment_id":null}"#,
            r#"{"deployment_id":""}"#,
            r#"{"deployment_id":"7; ls"}"#,
            r#"{"deployment_id":"123456789012345678901"}"#,
            r#"{"details":{}}"#,
            "not json",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
