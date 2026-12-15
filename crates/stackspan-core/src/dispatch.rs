//! Job dispatch (PRD FR-07): which plan nodes may start, and the exact,
//! validated workflow request for each. Only catalog tools map to workflows,
//! and every input is checked the same way the workflows check it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::plan::{CompiledPlan, PlanNode};

/// The maintainer-controlled workflow that runs each tool. Nothing else can
/// be dispatched.
pub fn workflow_for(tool: &str) -> Option<&'static str> {
    match tool {
        "build"
        | "unit_tests"
        | "dependency_scan"
        | "integration_tests"
        | "migration_compatibility"
        | "data_migration_check" => Some("stackspan-ci.yml"),
        "deploy_preview" | "preview_health" => Some("stackspan-preview.yml"),
        _ => None,
    }
}

/// One workflow_dispatch, ready to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchRequest {
    pub workflow: &'static str,
    pub node_id: String,
    pub attempt: u32,
    pub inputs: BTreeMap<&'static str, String>,
}

fn is_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `^[A-Za-z0-9_-]{1,64}$`, as the workflows validate ids.
fn is_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Builds the request for `node` of run `run_id` at commit `sha`. `jobs` are
/// the run's so far: `preview_health` checks the deployment one of them made.
pub fn request(
    node: &PlanNode,
    run_id: &str,
    sha: &str,
    attempt: u32,
    jobs: &[Job],
) -> Result<DispatchRequest, String> {
    let workflow =
        workflow_for(&node.id).ok_or_else(|| format!("“{}” has no approved workflow.", node.id))?;
    if !is_sha(sha) {
        return Err("The run's commit isn't a full 40-character SHA.".into());
    }
    if !is_id(run_id) || !is_id(&node.id) {
        return Err("The run or node id has characters the workflows refuse.".into());
    }
    if !(1..=10).contains(&attempt) {
        return Err(format!("Attempt {attempt} is out of range."));
    }
    let mut inputs = BTreeMap::new();
    inputs.insert("tool", node.id.clone());
    inputs.insert("sha", sha.to_owned());
    inputs.insert("stackspan_run_id", run_id.to_owned());
    inputs.insert("node_id", node.id.clone());
    inputs.insert("attempt", attempt.to_string());
    // A fixed fixture, never a model's or a pull request's choice.
    if node.id == "data_migration_check" {
        inputs.insert("fixture", "production_sample".to_string());
    }
    if node.id == "preview_health" {
        let deployment = latest(jobs)
            .get("deploy_preview")
            .filter(|j| j.status == JobStatus::Succeeded)
            .and_then(|j| j.evidence.as_ref()?.deployment_id.clone())
            .ok_or("The preview deployment didn't report its Amplify job, so its health can't be checked. Start a new run.")?;
        inputs.insert("deployment_id", deployment);
    }
    Ok(DispatchRequest {
        workflow,
        node_id: node.id.clone(),
        attempt,
        inputs,
    })
}

/// A node's job as Stackspan knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub node_id: String,
    pub attempt: u32,
    pub workflow: String,
    pub status: JobStatus,
    /// GitHub's workflow run, when GitHub reported it.
    pub workflow_run_id: Option<u64>,
    pub html_url: Option<String>,
    /// Seconds since 1970.
    pub dispatched_at: u64,
    /// Why it didn't start, didn't count or failed.
    pub error: Option<String>,
    /// GitHub's result, once collected (FR-08).
    #[serde(default)]
    pub evidence: Option<crate::results::Evidence>,
    /// For a check that didn't pass: what kind of failure, and whether
    /// another attempt should start (FR-10).
    #[serde(default)]
    pub failure: Option<crate::failure::Failure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    /// GitHub accepted the dispatch; results arrive with FR-08.
    Dispatched,
    /// GitHub refused or couldn't be reached; nothing is running.
    DispatchFailed,
    Succeeded,
    Failed,
    /// Finished, but the result can't count: cancelled, re-run by hand,
    /// missing its artifact, or not the run Stackspan dispatched.
    Inconclusive,
}

/// Nodes that can start now: not started yet (or due another attempt), and
/// every dependency's latest job succeeded. In plan order.
pub fn ready<'a>(plan: &'a CompiledPlan, jobs: &[Job]) -> Vec<&'a PlanNode> {
    let latest = latest(jobs);
    let succeeded: BTreeSet<&str> = latest
        .iter()
        .filter(|(_, job)| job.status == JobStatus::Succeeded)
        .map(|(node, _)| *node)
        .collect();
    plan.nodes
        .iter()
        .filter(|node| match latest.get(node.id.as_str()) {
            None => true,
            Some(job) => {
                job.status == JobStatus::DispatchFailed
                    || (job.failure.as_ref().is_some_and(|f| f.retry)
                        && job.attempt < crate::failure::MAX_ATTEMPTS)
            }
        })
        .filter(|node| {
            node.depends_on
                .iter()
                .all(|dep| succeeded.contains(dep.as_str()))
        })
        .collect()
}

/// The newest attempt per node.
pub fn latest(jobs: &[Job]) -> BTreeMap<&str, &Job> {
    let mut out: BTreeMap<&str, &Job> = BTreeMap::new();
    for job in jobs {
        match out.get(job.node_id.as_str()) {
            Some(seen) if seen.attempt >= job.attempt => {}
            _ => {
                out.insert(job.node_id.as_str(), job);
            }
        }
    }
    out
}

/// The attempt number a node's next dispatch uses.
pub fn next_attempt(jobs: &[Job], node_id: &str) -> u32 {
    jobs.iter()
        .filter(|j| j.node_id == node_id)
        .map(|j| j.attempt)
        .max()
        .unwrap_or(0)
        + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{PlanContext, compile};
    use crate::release_policy::PolicyDocument;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn plan() -> CompiledPlan {
        let policy = PolicyDocument::starter();
        compile(
            &PlanContext {
                policy: &policy,
                policy_version: None,
                triggered: &[],
                revision: 1,
            },
            None,
            "policy",
        )
    }

    fn job(node: &str, attempt: u32, status: JobStatus) -> Job {
        Job {
            node_id: node.into(),
            attempt,
            workflow: "stackspan-ci.yml".into(),
            status,
            workflow_run_id: None,
            html_url: None,
            dispatched_at: 0,
            error: None,
            evidence: None,
            failure: None,
        }
    }

    fn ids(nodes: Vec<&PlanNode>) -> Vec<&str> {
        nodes.into_iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn only_nodes_with_finished_dependencies_start() {
        let plan = plan();
        assert_eq!(ids(ready(&plan, &[])), vec!["build", "dependency_scan"]);
        let jobs = [
            job("build", 1, JobStatus::Succeeded),
            job("dependency_scan", 1, JobStatus::Dispatched),
        ];
        assert_eq!(ids(ready(&plan, &jobs)), vec!["unit_tests"]);
        // A failed dispatch can be sent again; a failed check can't (that's FR-10).
        let jobs = [
            job("build", 1, JobStatus::DispatchFailed),
            job("dependency_scan", 1, JobStatus::Failed),
        ];
        assert_eq!(ids(ready(&plan, &jobs)), vec!["build"]);
        assert_eq!(next_attempt(&jobs, "build"), 2);
    }

    #[test]
    fn a_failure_due_a_retry_starts_again_up_to_the_attempt_cap() {
        use crate::failure::{Failure, FailureClass};
        let plan = plan();
        let failed = |attempt: u32, retry: bool| Job {
            failure: Some(Failure {
                class: FailureClass::Infrastructure,
                step: Some("Install dependencies".into()),
                retry,
                retried_by: None,
            }),
            ..job("dependency_scan", attempt, JobStatus::Failed)
        };
        let base = job("build", 1, JobStatus::Dispatched);
        assert_eq!(
            ids(ready(&plan, &[base.clone(), failed(1, false)])),
            Vec::<&str>::new()
        );
        let jobs = [base.clone(), failed(1, true)];
        assert_eq!(ids(ready(&plan, &jobs)), vec!["dependency_scan"]);
        assert_eq!(next_attempt(&jobs, "dependency_scan"), 2);
        // The workflows refuse an eleventh attempt.
        assert!(ready(&plan, &[base, failed(10, true)]).is_empty());
    }

    #[test]
    fn requests_carry_only_validated_inputs() {
        let plan = plan();
        let build = &plan.nodes[0];
        let req = request(build, "1797283000000-3f9c2a1", SHA, 1, &[]).unwrap();
        assert_eq!(req.workflow, "stackspan-ci.yml");
        assert_eq!(req.inputs["sha"], SHA);
        assert_eq!(req.inputs["attempt"], "1");
        assert!(!req.inputs.contains_key("deployment_id"));
        let health = plan
            .nodes
            .iter()
            .find(|n| n.id == "preview_health")
            .unwrap();
        // The health check needs the Amplify job the latest deployment made.
        let deploy = |attempt, status, id: Option<&str>| -> Job {
            serde_json::from_value(serde_json::json!({
                "node_id": "deploy_preview", "attempt": attempt, "workflow": "stackspan-preview.yml",
                "status": status, "workflow_run_id": 9, "html_url": null, "dispatched_at": 1, "error": null,
                "evidence": { "conclusion": "success", "workflow_sha": SHA, "run_attempt": 1,
                              "artifacts": [], "collected_at": 2, "deployment_id": id }
            }))
            .unwrap()
        };
        let jobs = [
            deploy(1, "succeeded", Some("6")),
            deploy(2, "succeeded", Some("7")),
        ];
        let req = request(health, "r1", SHA, 1, &jobs).unwrap();
        assert_eq!(req.workflow, "stackspan-preview.yml");
        assert_eq!(req.inputs["deployment_id"], "7");
        assert!(request(health, "r1", SHA, 1, &[]).is_err());
        assert!(request(health, "r1", SHA, 1, &[deploy(1, "succeeded", None)]).is_err());
        assert!(request(health, "r1", SHA, 1, &[deploy(1, "failed", Some("7"))]).is_err());

        assert!(request(build, "r1", "abc", 1, &[]).is_err());
        assert!(request(build, "r1", &SHA.to_uppercase(), 1, &[]).is_err());
        assert!(request(build, "r1; rm -rf /", SHA, 1, &[]).is_err());
        assert!(request(build, "r1", SHA, 0, &[]).is_err());
        let mut rogue = build.clone();
        rogue.id = "shell".into();
        assert!(request(&rogue, "r1", SHA, 1, &[]).is_err());
    }
}
