//! Adaptive replanning (PRD FR-09): a fixed rule turns a check's result into
//! a new plan revision that adds an authorized check.
//!
//! The rule only ever adds catalog tools, keeps every node and finished
//! result of the current plan, and respects the policy's revision and time
//! limits. That is why it may act on what a job reported about itself: the
//! worst a forged report can do is ask for more checking.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::dispatch::{Job, JobStatus, latest};
use crate::plan::{CompiledPlan, Origin, PlanNode, catalog_edges, longest, order, tool};

/// Why a plan changed, kept on the run next to every revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    /// The revision this produced (2 for the first change).
    pub revision: u32,
    /// Checks added; empty when a needed change was refused.
    pub added: Vec<String>,
    pub reason: String,
    /// The result it rests on.
    pub evidence_node: String,
    pub evidence_attempt: u32,
    pub workflow_run_id: Option<u64>,
    /// Seconds since 1970.
    pub at: u64,
}

/// What the rule decided.
#[derive(Debug, Clone, PartialEq)]
pub enum Adaptation {
    /// Nothing in the results calls for a change.
    None,
    /// A new plan, and the record of why.
    Revised(Box<CompiledPlan>, Revision),
    /// A change was called for but the policy doesn't allow it: the record
    /// says why, and the run can't pass without a person deciding.
    Refused(Revision),
}

/// Checks the run's finished results against the rule:
/// a migration that dropped columns needs the data migration check, which
/// applies it again to a database holding production-shaped rows.
pub fn adapt(
    plan: &CompiledPlan,
    jobs: &[Job],
    max_revisions: u32,
    max_minutes: u32,
    now: u64,
) -> Adaptation {
    let latest = latest(jobs);
    let Some(migration) = latest
        .get("migration_compatibility")
        .filter(|j| j.status == JobStatus::Succeeded)
    else {
        return Adaptation::None;
    };
    let dropped = migration
        .evidence
        .as_ref()
        .map(|e| e.dropped_columns.clone())
        .unwrap_or_default();
    let needed = "data_migration_check";
    if dropped.is_empty() || plan.nodes.iter().any(|n| n.id == needed) {
        return Adaptation::None;
    }
    let shown: Vec<&str> = dropped.iter().take(3).map(String::as_str).collect();
    let more = dropped.len().saturating_sub(shown.len());
    let what = format!(
        "The migration check dropped {}{}",
        shown.join(", "),
        if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        }
    );
    let record = |added: Vec<String>, reason: String| Revision {
        revision: plan.revision + u32::from(!added.is_empty()),
        added,
        reason,
        evidence_node: migration.node_id.clone(),
        evidence_attempt: migration.attempt,
        workflow_run_id: migration.workflow_run_id,
        at: now,
    };

    if plan.revision > max_revisions {
        return Adaptation::Refused(record(
            Vec::new(),
            format!(
                "{what}, so the migration has to be checked against existing data, but the policy allows {max_revisions} plan revisions and they're used up. A maintainer has to decide."
            ),
        ));
    }

    // Edges from the catalog, except into nodes that already started: a
    // running or finished check can't be made to wait after the fact.
    let started: BTreeSet<&str> = latest.keys().copied().collect();
    let mut names: BTreeSet<String> = plan.nodes.iter().map(|n| n.id.clone()).collect();
    names.insert(needed.to_string());
    let mut edges: BTreeSet<(String, String)> = plan
        .nodes
        .iter()
        .flat_map(|n| n.depends_on.iter().map(|d| (d.clone(), n.id.clone())))
        .collect();
    for (from, to) in catalog_edges(&names) {
        if (from == needed || to == needed) && !(from == needed && started.contains(to.as_str())) {
            edges.insert((from, to));
        }
    }
    let Some(ordered) = order(names.iter(), &edges) else {
        return Adaptation::None;
    };
    let estimated = longest(&names, &edges);
    if estimated > max_minutes || tool(needed).is_none() {
        return Adaptation::Refused(record(
            Vec::new(),
            format!(
                "{what}, so the migration has to be checked against existing data, but that doesn't fit the policy's {max_minutes}-minute limit (about {estimated} min). A maintainer has to decide."
            ),
        ));
    }

    let reason = format!(
        "{what}. The data migration check applies it to a database with production-shaped rows, where a dropped column can break existing data."
    );
    let nodes = ordered
        .into_iter()
        .map(|id| {
            let mut node = plan
                .nodes
                .iter()
                .find(|n| n.id == id)
                .cloned()
                .unwrap_or(PlanNode {
                    id: id.clone(),
                    depends_on: Vec::new(),
                    origin: Origin::Evidence {
                        from: migration.node_id.clone(),
                    },
                    reason: reason.clone(),
                });
            node.depends_on = edges
                .iter()
                .filter(|(_, to)| *to == id)
                .map(|(from, _)| from.clone())
                .collect();
            node
        })
        .collect();
    let mut revised = plan.clone();
    revised.revision = plan.revision + 1;
    revised.nodes = nodes;
    revised.estimated_minutes = estimated;
    revised.within_limits = true;
    revised.corrections = Vec::new();
    Adaptation::Revised(Box::new(revised), record(vec![needed.to_string()], reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{PlanContext, compile};
    use crate::release_policy::PolicyDocument;
    use crate::results::{Evidence, reported_dropped_columns};

    fn plan() -> CompiledPlan {
        let policy = PolicyDocument::starter();
        compile(
            &PlanContext {
                policy: &policy,
                policy_version: None,
                triggered: &["database_schema_changed".to_string()],
                revision: 1,
            },
            None,
            "policy",
        )
    }

    fn job(node: &str, status: JobStatus, dropped: &[&str]) -> Job {
        Job {
            node_id: node.into(),
            attempt: 1,
            workflow: "stackspan-ci.yml".into(),
            status,
            workflow_run_id: Some(7),
            html_url: None,
            dispatched_at: 0,
            error: None,
            evidence: Some(Evidence {
                conclusion: Some("success".into()),
                workflow_sha: String::new(),
                run_attempt: 1,
                artifacts: Vec::new(),
                collected_at: 0,
                dropped_columns: dropped.iter().map(|s| s.to_string()).collect(),
                deployment_id: None,
            }),
            failure: None,
        }
    }

    #[test]
    fn a_dropped_column_adds_a_data_check_and_keeps_results() {
        let plan = plan();
        assert!(plan.nodes.iter().any(|n| n.id == "migration_compatibility"));
        assert!(!plan.nodes.iter().any(|n| n.id == "data_migration_check"));
        let jobs = vec![
            job("build", JobStatus::Succeeded, &[]),
            job("unit_tests", JobStatus::Succeeded, &[]),
            job(
                "migration_compatibility",
                JobStatus::Succeeded,
                &["orders.legacy_status"],
            ),
        ];
        let Adaptation::Revised(revised, record) = adapt(&plan, &jobs, 3, 30, 5) else {
            panic!("expected a revision");
        };
        assert_eq!((revised.revision, record.revision), (2, 2));
        assert_eq!(record.added, vec!["data_migration_check"]);
        assert!(record.reason.contains("orders.legacy_status"));
        // Every node of revision 1 is still there, so its results still count.
        for node in &plan.nodes {
            assert!(
                revised.nodes.iter().any(|n| n.id == node.id),
                "{} kept",
                node.id
            );
        }
        let added = revised
            .nodes
            .iter()
            .find(|n| n.id == "data_migration_check")
            .unwrap();
        assert_eq!(added.depends_on, vec!["build"]);
        assert_eq!(
            added.origin,
            Origin::Evidence {
                from: "migration_compatibility".into()
            }
        );
        // The preview hasn't started, so it now waits on the new check too.
        let preview = revised
            .nodes
            .iter()
            .find(|n| n.id == "deploy_preview")
            .unwrap();
        assert!(
            preview
                .depends_on
                .contains(&"data_migration_check".to_string())
        );
        // Same longest chain as before: it runs beside integration tests.
        assert_eq!(revised.estimated_minutes, plan.estimated_minutes);
        // Applying the rule again changes nothing: the check is in the plan.
        assert_eq!(adapt(&revised, &jobs, 3, 30, 5), Adaptation::None);
    }

    #[test]
    fn nothing_dropped_or_no_budget_means_no_new_plan() {
        let plan = plan();
        let clean = vec![job("migration_compatibility", JobStatus::Succeeded, &[])];
        assert_eq!(adapt(&plan, &clean, 3, 30, 0), Adaptation::None);
        let failed = vec![job("migration_compatibility", JobStatus::Failed, &["a.b"])];
        assert_eq!(adapt(&plan, &failed, 3, 30, 0), Adaptation::None);
        let dropped = vec![job(
            "migration_compatibility",
            JobStatus::Succeeded,
            &["a.b"],
        )];
        assert!(matches!(
            adapt(&plan, &dropped, 0, 30, 0),
            Adaptation::Refused(_)
        ));
        assert!(matches!(
            adapt(&plan, &dropped, 3, 5, 0),
            Adaptation::Refused(_)
        ));
    }

    #[test]
    fn reports_are_read_strictly() {
        let ok = br#"{"details":{"dropped_columns":["orders.legacy_status","Bad.Name","x; drop","t.c"]}}"#;
        assert_eq!(
            reported_dropped_columns(ok),
            vec!["orders.legacy_status", "t.c"]
        );
        assert!(reported_dropped_columns(b"not json").is_empty());
        assert!(reported_dropped_columns(br#"{"details":{}}"#).is_empty());
    }
}
