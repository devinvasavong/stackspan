//! The release gate (PRD FR-11), approval binding (FR-13) and the
//! release-ready evidence manifest (FR-14).
//!
//! The gate is independent of the planner. It works out what the policy
//! requires from the policy, the change analysis and the evidence-driven
//! revisions, never from the plan's own node list. Then it looks for a
//! result that counts for each requirement. A model that left a check out of
//! its plan, or a plan edited by hand, can't make a release ready.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::change_analysis::ChangeAnalysis;
use crate::dispatch::{Job, JobStatus, latest};
use crate::release_policy::PolicyDocument;
use crate::replan::Revision;
use crate::results::{ArtifactRef, build_artifact};

/// Why a check is required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Because {
    /// In the policy's `required_checks`.
    Required,
    /// The change analysis found this kind of change.
    Condition { condition: String },
    /// Another check's result called for it (a plan revision).
    Evidence { from: String },
}

/// What the gate saw for one required check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    pub check: String,
    /// Every reason it's required, in the order above.
    pub because: Vec<Because>,
    /// The result that satisfies it; `None` when blocked.
    pub satisfied_by: Option<Satisfier>,
    /// Why it doesn't count yet; `None` when satisfied.
    pub blocker: Option<String>,
}

/// A result that counts: GitHub's own record of a workflow run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Satisfier {
    pub attempt: u32,
    pub workflow_run_id: u64,
    pub html_url: Option<String>,
    /// The default-branch commit the workflow definition ran from.
    pub workflow_sha: String,
    /// Seconds since 1970.
    pub collected_at: u64,
    pub artifacts: Vec<ArtifactRef>,
}

/// The gate's verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub ready: bool,
    /// The policy version it judged against; `None` is the recommended policy.
    pub policy_version: Option<u32>,
    pub plan_revision: u32,
    pub checks: Vec<CheckResult>,
    /// Problems with the run as a whole, before any single check.
    pub blockers: Vec<String>,
    /// Seconds since 1970.
    pub evaluated_at: u64,
}

impl Gate {
    /// Everything keeping the run from release, run-wide problems first.
    pub fn all_blockers(&self) -> Vec<String> {
        self.blockers
            .iter()
            .cloned()
            .chain(
                self.checks
                    .iter()
                    .filter_map(|c| c.blocker.as_ref().map(|b| format!("{}: {b}", c.check))),
            )
            .collect()
    }
}

/// What the gate judges: everything comes from the stored run.
pub struct GateInput<'a> {
    /// The policy version the run was planned under.
    pub policy: &'a PolicyDocument,
    pub policy_version: Option<u32>,
    pub head_sha: &'a str,
    pub analysis: Option<&'a ChangeAnalysis>,
    pub plan_revision: u32,
    pub revisions: &'a [Revision],
    pub jobs: &'a [Job],
    pub now: u64,
}

/// The checks the policy requires for this change, each with its reasons.
pub fn requirements(
    policy: &PolicyDocument,
    analysis: &ChangeAnalysis,
    revisions: &[Revision],
) -> Vec<(String, Vec<Because>)> {
    let mut out: BTreeMap<String, Vec<Because>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut add = |check: &str, because: Because| {
        let entry = out.entry(check.to_owned()).or_insert_with(|| {
            order.push(check.to_owned());
            Vec::new()
        });
        if !entry.contains(&because) {
            entry.push(because);
        }
    };
    for check in &policy.release.required_checks {
        add(check, Because::Required);
    }
    let triggered = analysis.triggered();
    for condition in &policy.release.conditions {
        if triggered.contains(&condition.when) {
            for check in &condition.require {
                add(
                    check,
                    Because::Condition {
                        condition: condition.when.clone(),
                    },
                );
            }
        }
    }
    for revision in revisions {
        for check in &revision.added {
            add(
                check,
                Because::Evidence {
                    from: revision.evidence_node.clone(),
                },
            );
        }
    }
    order
        .into_iter()
        .map(|check| {
            let because = out.remove(&check).unwrap_or_default();
            (check, because)
        })
        .collect()
}

/// Judges the run. Ready only when there's nothing run-wide in the way and
/// every required check has a result that counts.
pub fn evaluate(input: &GateInput) -> Gate {
    let mut blockers = Vec::new();
    let checks = match input.analysis {
        None => {
            blockers.push(
                "The change analysis is missing, so the checks this change needs are unknown."
                    .into(),
            );
            Vec::new()
        }
        Some(analysis) => {
            let latest = latest(input.jobs);
            requirements(input.policy, analysis, input.revisions)
                .into_iter()
                .map(|(check, because)| {
                    let (satisfied_by, blocker) =
                        match judge(&check, latest.get(check.as_str()).copied(), input.head_sha) {
                            Ok(satisfier) => (Some(satisfier), None),
                            Err(why) => (None, Some(why)),
                        };
                    CheckResult {
                        check,
                        because,
                        satisfied_by,
                        blocker,
                    }
                })
                .collect()
        }
    };
    for refused in input.revisions.iter().filter(|r| r.added.is_empty()) {
        blockers.push(format!(
            "A result from {} called for more checking than the policy's limits allow: {}",
            refused.evidence_node, refused.reason
        ));
    }
    let ready = blockers.is_empty() && checks.iter().all(|c| c.blocker.is_none());
    Gate {
        ready,
        policy_version: input.policy_version,
        plan_revision: input.plan_revision,
        checks,
        blockers,
        evaluated_at: input.now,
    }
}

/// The result that satisfies `check`, or why there isn't one.
fn judge(check: &str, job: Option<&Job>, head_sha: &str) -> Result<Satisfier, String> {
    let Some(job) = job else {
        return Err("no result: it never ran".into());
    };
    match job.status {
        JobStatus::Succeeded => {}
        JobStatus::Dispatched => return Err("still running".into()),
        JobStatus::DispatchFailed => return Err("GitHub didn't start it".into()),
        JobStatus::Failed => return Err("it failed".into()),
        JobStatus::Inconclusive => return Err("its result doesn't count".into()),
    }
    let Some(evidence) = &job.evidence else {
        return Err("it has no collected evidence".into());
    };
    let Some(workflow_run_id) = job.workflow_run_id else {
        return Err("it isn't tied to a workflow run".into());
    };
    if evidence.conclusion.as_deref() != Some("success") || evidence.run_attempt != 1 {
        return Err("GitHub's record doesn't show the dispatched run succeeding".into());
    }
    if check == "build" {
        let name = build_artifact(head_sha);
        let built = evidence
            .artifacts
            .iter()
            .any(|a| a.name == name && a.digest.is_some() && !a.expired);
        if !built {
            return Err(format!("its artifact {name} is missing or expired"));
        }
    }
    Ok(Satisfier {
        attempt: job.attempt,
        workflow_run_id,
        html_url: job.html_url.clone(),
        workflow_sha: evidence.workflow_sha.clone(),
        collected_at: evidence.collected_at,
        artifacts: evidence.artifacts.clone(),
    })
}

/// What an approval is bound to (FR-13). If any part changes, the approval
/// no longer applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub head_sha: String,
    pub policy_version: Option<u32>,
    pub plan_revision: u32,
    /// `sha256:…` of the build artifact.
    pub build_digest: Option<String>,
    /// The workflow run that verified the preview's health.
    pub preview_workflow_run_id: Option<u64>,
    pub preview_url: Option<String>,
}

/// The binding for a ready gate.
pub fn binding(gate: &Gate, head_sha: &str, preview_url: Option<String>) -> Binding {
    let satisfied = |check: &str| {
        gate.checks
            .iter()
            .find(|c| c.check == check)
            .and_then(|c| c.satisfied_by.as_ref())
    };
    let build_name = build_artifact(head_sha);
    let build_digest = satisfied("build").and_then(|s| {
        s.artifacts
            .iter()
            .find(|a| a.name == build_name)
            .and_then(|a| a.digest.clone())
    });
    let preview = satisfied("preview_health");
    Binding {
        head_sha: head_sha.to_owned(),
        policy_version: gate.policy_version,
        plan_revision: gate.plan_revision,
        build_digest,
        preview_workflow_run_id: preview.map(|s| s.workflow_run_id),
        preview_url: preview.and(preview_url),
    }
}

/// The record a release-ready decision produces (FR-14). It says what was
/// checked and who approved it; it deploys nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub repository: String,
    pub pull_request: u64,
    pub base_ref: String,
    pub binding: Binding,
    pub checks: Vec<CheckResult>,
    pub approved_by: String,
    /// Seconds since 1970.
    pub approved_at: u64,
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::Evidence;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn analysis(conditions: &[&str]) -> ChangeAnalysis {
        let mut analysis = crate::change_analysis::analyze(&[], 0);
        analysis.conditions = conditions
            .iter()
            .map(|c| crate::change_analysis::ConditionEvidence {
                condition: (*c).into(),
                reason: String::new(),
                files: vec!["db/migrations/1.sql".into()],
            })
            .collect();
        analysis
    }

    fn passed(node: &str) -> Job {
        Job {
            node_id: node.into(),
            attempt: 1,
            workflow: "stackspan-ci.yml".into(),
            status: JobStatus::Succeeded,
            workflow_run_id: Some(9),
            html_url: Some("https://github.com/o/r/actions/runs/9".into()),
            dispatched_at: 1,
            error: None,
            evidence: Some(Evidence {
                conclusion: Some("success".into()),
                workflow_sha: "f".repeat(40),
                run_attempt: 1,
                artifacts: if node == "build" {
                    vec![ArtifactRef {
                        id: 1,
                        name: build_artifact(SHA),
                        digest: Some("sha256:abc".into()),
                        size_in_bytes: 10,
                        expired: false,
                    }]
                } else {
                    Vec::new()
                },
                collected_at: 2,
                dropped_columns: Vec::new(),
                deployment_id: None,
            }),
            failure: None,
        }
    }

    fn baseline() -> Vec<Job> {
        [
            "build",
            "unit_tests",
            "dependency_scan",
            "deploy_preview",
            "preview_health",
        ]
        .map(passed)
        .to_vec()
    }

    fn gate(analysis: Option<&ChangeAnalysis>, revisions: &[Revision], jobs: &[Job]) -> Gate {
        evaluate(&GateInput {
            policy: &PolicyDocument::starter(),
            policy_version: Some(3),
            head_sha: SHA,
            analysis,
            plan_revision: 1,
            revisions,
            jobs,
            now: 5,
        })
    }

    #[test]
    fn ready_only_when_every_required_check_has_a_result_that_counts() {
        let plain = analysis(&[]);
        let ready = gate(Some(&plain), &[], &baseline());
        assert!(ready.ready, "{:?}", ready.all_blockers());
        assert_eq!(
            ready
                .checks
                .iter()
                .map(|c| c.check.as_str())
                .collect::<Vec<_>>(),
            ["build", "unit_tests", "dependency_scan", "preview_health"]
        );

        // The plan doesn't matter: a required check nobody ran blocks.
        let mut jobs = baseline();
        jobs.retain(|j| j.node_id != "dependency_scan");
        let missing = gate(Some(&plain), &[], &jobs);
        assert!(!missing.ready);
        assert_eq!(
            missing.all_blockers(),
            ["dependency_scan: no result: it never ran"]
        );
    }

    #[test]
    fn a_triggered_condition_adds_its_checks() {
        let schema = analysis(&["database_schema_changed"]);
        let blocked = gate(Some(&schema), &[], &baseline());
        assert!(!blocked.ready);
        let migration = blocked
            .checks
            .iter()
            .find(|c| c.check == "migration_compatibility")
            .unwrap();
        assert_eq!(
            migration.because,
            [Because::Condition {
                condition: "database_schema_changed".into()
            }]
        );
        let mut jobs = baseline();
        jobs.extend(["migration_compatibility", "integration_tests"].map(passed));
        assert!(gate(Some(&schema), &[], &jobs).ready);

        // Files it couldn't read could be anything: every condition applies.
        let mut unread = analysis(&[]);
        unread.total_files = 400;
        assert!(!gate(Some(&unread), &[], &baseline()).ready);
        assert!(gate(Some(&unread), &[], &jobs).ready);
    }

    #[test]
    fn results_that_dont_count_block() {
        let plain = analysis(&[]);
        let with = |node: &str, change: &dyn Fn(&mut Job)| {
            let mut jobs = baseline();
            change(jobs.iter_mut().find(|j| j.node_id == node).unwrap());
            gate(Some(&plain), &[], &jobs).all_blockers()
        };
        assert_eq!(
            with("unit_tests", &|j| j.status = JobStatus::Failed),
            ["unit_tests: it failed"]
        );
        assert_eq!(
            with("unit_tests", &|j| j.status = JobStatus::Inconclusive),
            ["unit_tests: its result doesn't count"]
        );
        assert_eq!(
            with("unit_tests", &|j| j
                .evidence
                .as_mut()
                .unwrap()
                .run_attempt = 2),
            ["unit_tests: GitHub's record doesn't show the dispatched run succeeding"]
        );
        assert_eq!(
            with("build", &|j| j.evidence.as_mut().unwrap().artifacts[0]
                .expired = true)[0],
            format!(
                "build: its artifact {} is missing or expired",
                build_artifact(SHA)
            )
        );
        // A later attempt replaces an earlier one, either way.
        let mut jobs = baseline();
        let mut retry = passed("unit_tests");
        retry.attempt = 2;
        retry.status = JobStatus::Failed;
        jobs.push(retry);
        assert!(!gate(Some(&plain), &[], &jobs).ready);
    }

    #[test]
    fn evidence_added_checks_and_refusals_count() {
        let plain = analysis(&[]);
        let revision = |added: &[&str]| Revision {
            revision: 2,
            added: added.iter().map(|s| (*s).into()).collect(),
            reason: "orders.legacy_status was dropped".into(),
            evidence_node: "migration_compatibility".into(),
            evidence_attempt: 1,
            workflow_run_id: Some(9),
            at: 1,
        };
        let added = [revision(&["data_migration_check"])];
        let blocked = gate(Some(&plain), &added, &baseline());
        assert_eq!(
            blocked.all_blockers(),
            ["data_migration_check: no result: it never ran"]
        );
        let refused = gate(Some(&plain), &[revision(&[])], &baseline());
        assert!(!refused.ready);
        assert!(refused.blockers[0].contains("limits allow"));
        assert!(!gate(None, &[], &baseline()).ready);
    }

    #[test]
    fn the_binding_names_the_build_and_the_preview() {
        let plain = analysis(&[]);
        let ready = gate(Some(&plain), &[], &baseline());
        let bound = binding(&ready, SHA, Some("https://p.example".into()));
        assert_eq!(bound.build_digest.as_deref(), Some("sha256:abc"));
        assert_eq!(bound.preview_workflow_run_id, Some(9));
        assert_eq!(bound.preview_url.as_deref(), Some("https://p.example"));
        assert_eq!((bound.policy_version, bound.plan_revision), (Some(3), 1));
    }
}
