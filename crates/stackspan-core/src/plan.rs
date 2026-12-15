//! Plan compilation (PRD FR-05, §8 "Planning contract"). A model may propose
//! an execution graph; this compiler alone decides what can run. It always
//! returns a valid, acyclic, bounded plan that contains every check the
//! policy requires, and records each correction it made to the proposal.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::release_policy::PolicyDocument;

/// One tool of the fixed execution catalog (PRD §10).
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// Tools that must finish first whenever both are in a plan.
    pub after: &'static [&'static str],
    /// Tools this one cannot run without; added when missing.
    pub needs: &'static [&'static str],
    /// Rough duration, for the execution-time budget.
    pub minutes: u32,
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "build",
        description: "Build the commit and record the artifact identity.",
        after: &[],
        needs: &[],
        minutes: 4,
    },
    Tool {
        name: "unit_tests",
        description: "Run the unit test suite.",
        after: &["build"],
        needs: &["build"],
        minutes: 3,
    },
    Tool {
        name: "dependency_scan",
        description: "Scan dependencies for known vulnerabilities.",
        after: &[],
        needs: &[],
        minutes: 2,
    },
    Tool {
        name: "integration_tests",
        description: "Run the approved integration suite.",
        after: &["build"],
        needs: &["build"],
        minutes: 6,
    },
    Tool {
        name: "migration_compatibility",
        description: "Apply migrations to a disposable database and check compatibility.",
        after: &["build"],
        needs: &["build"],
        minutes: 5,
    },
    Tool {
        name: "data_migration_check",
        description: "Apply migrations to a disposable database loaded with production-shaped rows.",
        after: &["build"],
        needs: &["build"],
        minutes: 5,
    },
    Tool {
        name: "deploy_preview",
        description: "Deploy the verified build to the isolated preview target.",
        // Deployment waits for every pre-deployment gate in the plan.
        after: &[
            "build",
            "unit_tests",
            "dependency_scan",
            "integration_tests",
            "migration_compatibility",
            "data_migration_check",
        ],
        needs: &["build"],
        minutes: 4,
    },
    Tool {
        name: "preview_health",
        description: "Check the preview's health endpoint.",
        after: &["deploy_preview"],
        needs: &["deploy_preview"],
        minutes: 1,
    },
];

/// Never more nodes than the catalog has tools: each tool runs at most once
/// per revision.
pub const MAX_NODES: usize = 8;

pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// What a model proposes. Unknown keys are refused, so a proposal can't
/// smuggle in parameters (workflow paths, URLs, credentials).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanProposal {
    pub nodes: Vec<ProposedNode>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposedNode {
    pub id: String,
    pub tool: String,
    #[serde(default, alias = "dependsOn")]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub reason: String,
}

/// Why a node is in the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    /// In the policy's `required_checks`.
    Required,
    /// Required by a condition the change analysis triggered.
    Condition { condition: String },
    /// Needed by another node (e.g. a build before tests).
    Prerequisite,
    /// Optional, chosen by the planner.
    Proposed,
    /// Added by a plan revision because of another check's result (FR-09).
    Evidence { from: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanNode {
    /// The tool name; a tool appears at most once.
    pub id: String,
    pub depends_on: Vec<String>,
    pub origin: Origin,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledPlan {
    pub revision: u32,
    pub policy_version: Option<u32>,
    /// In an order that respects every dependency.
    pub nodes: Vec<PlanNode>,
    pub summary: String,
    /// Where the proposal came from: a model id, or "policy" when none.
    pub planner: String,
    /// Every correction the compiler made, in plain words.
    pub corrections: Vec<String>,
    pub estimated_minutes: u32,
    /// False when even the required checks can't fit the time limit; the
    /// run must not start then.
    pub within_limits: bool,
    /// Model calls spent on this plan (FR-17): 0 or 1. Zero for plans saved
    /// before calls were counted.
    #[serde(default)]
    pub model_calls: u32,
}

/// Input from the run: the policy and the conditions its analysis triggered.
pub struct PlanContext<'a> {
    pub policy: &'a PolicyDocument,
    pub policy_version: Option<u32>,
    pub triggered: &'a [String],
    pub revision: u32,
}

/// The checks the policy makes mandatory for this change, with their origin.
pub fn mandatory(ctx: &PlanContext) -> BTreeMap<String, Origin> {
    let mut out = BTreeMap::new();
    for check in &ctx.policy.release.required_checks {
        out.insert(check.clone(), Origin::Required);
    }
    for condition in &ctx.policy.release.conditions {
        if ctx.triggered.contains(&condition.when) {
            for check in &condition.require {
                out.entry(check.clone()).or_insert(Origin::Condition {
                    condition: condition.when.clone(),
                });
            }
        }
    }
    out
}

/// Compiles `proposal` (or the policy alone when `None`) into a plan.
pub fn compile(ctx: &PlanContext, proposal: Option<&PlanProposal>, planner: &str) -> CompiledPlan {
    let mut corrections = Vec::new();
    let required = mandatory(ctx);

    // 1. Accept proposed nodes that name catalog tools, once each.
    let mut nodes: BTreeMap<String, PlanNode> = BTreeMap::new();
    let mut id_to_tool: BTreeMap<String, String> = BTreeMap::new();
    let mut proposed_edges: Vec<(String, String)> = Vec::new();
    if let Some(proposal) = proposal {
        for node in &proposal.nodes {
            let Some(tool) = tool(&node.tool) else {
                corrections.push(format!(
                    "Dropped “{}”: “{}” isn't in the tool catalog.",
                    node.id, node.tool
                ));
                continue;
            };
            if id_to_tool.contains_key(&node.id) || nodes.contains_key(tool.name) {
                corrections.push(format!(
                    "Dropped a second “{}” node: each tool runs once per plan.",
                    tool.name
                ));
                continue;
            }
            id_to_tool.insert(node.id.clone(), tool.name.into());
            nodes.insert(
                tool.name.into(),
                PlanNode {
                    id: tool.name.into(),
                    depends_on: Vec::new(),
                    origin: required.get(tool.name).cloned().unwrap_or(Origin::Proposed),
                    reason: clip(&node.reason),
                },
            );
        }
        for node in &proposal.nodes {
            let Some(to) = id_to_tool.get(&node.id) else {
                continue;
            };
            for dep in &node.depends_on {
                match id_to_tool.get(dep) {
                    Some(from) if from != to => proposed_edges.push((from.clone(), to.clone())),
                    Some(_) => {
                        corrections.push(format!("Removed “{}” depending on itself.", node.id))
                    }
                    None => {
                        corrections.push(format!("Removed “{}” → “{dep}”: no such node.", node.id))
                    }
                }
            }
        }
    }

    // 2. Restore every mandatory check the proposal left out.
    for (check, origin) in &required {
        if tool(check).is_none() {
            continue; // The policy validator already refuses these.
        }
        if !nodes.contains_key(check) {
            if proposal.is_some() {
                corrections.push(format!("Added “{check}”: {}.", origin_words(origin)));
            }
            nodes.insert(
                check.clone(),
                PlanNode {
                    id: check.clone(),
                    depends_on: Vec::new(),
                    origin: origin.clone(),
                    reason: String::new(),
                },
            );
        }
    }

    // 3. Add prerequisites (a build before tests, a deployment before health).
    let mut queue: Vec<String> = nodes.keys().cloned().collect();
    while let Some(name) = queue.pop() {
        for need in tool(&name).map_or(&[][..], |t| t.needs) {
            if !nodes.contains_key(*need) {
                if proposal.is_some() {
                    corrections.push(format!("Added “{need}”: “{name}” can't run without it."));
                }
                nodes.insert(
                    (*need).into(),
                    PlanNode {
                        id: (*need).into(),
                        depends_on: Vec::new(),
                        origin: Origin::Prerequisite,
                        reason: String::new(),
                    },
                );
                queue.push((*need).into());
            }
        }
    }

    // 4. Over the time limit: drop optional nodes, longest first, while no
    //    remaining node needs them.
    let limit = ctx.policy.release.limits.max_execution_minutes;
    loop {
        let total = estimate(nodes.keys());
        if total <= limit {
            break;
        }
        let needed: BTreeSet<&str> = nodes
            .keys()
            .flat_map(|n| tool(n).map_or(&[][..], |t| t.needs))
            .copied()
            .collect();
        let droppable = nodes
            .values()
            .filter(|n| n.origin == Origin::Proposed && !needed.contains(n.id.as_str()))
            .max_by_key(|n| tool(&n.id).map_or(0, |t| t.minutes))
            .map(|n| n.id.clone());
        match droppable {
            Some(id) => {
                corrections.push(format!(
                    "Dropped optional “{id}” to stay within the {limit}-minute limit."
                ));
                nodes.remove(&id);
            }
            None => break,
        }
    }
    // 5. Edges: catalog ordering always; proposed edges only if they keep the
    //    graph acyclic.
    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    for name in nodes.keys() {
        for before in tool(name).map_or(&[][..], |t| t.after) {
            if nodes.contains_key(*before) {
                edges.insert(((*before).into(), name.clone()));
            }
        }
    }
    for (from, to) in proposed_edges {
        if !nodes.contains_key(&from)
            || !nodes.contains_key(&to)
            || edges.contains(&(from.clone(), to.clone()))
        {
            continue;
        }
        let mut trial = edges.clone();
        trial.insert((from.clone(), to.clone()));
        let names: BTreeSet<String> = nodes.keys().cloned().collect();
        if order(nodes.keys(), &trial).is_none() {
            corrections.push(format!(
                "Ignored “{to}” waiting for “{from}”: it would create a cycle."
            ));
        } else if longest(&names, &trial) > limit.max(longest(&names, &edges)) {
            corrections.push(format!(
                "Ignored “{to}” waiting for “{from}”: it would push the run past the {limit}-minute limit."
            ));
        } else {
            edges = trial;
        }
    }
    let ordered = order(nodes.keys(), &edges).expect("catalog ordering is acyclic");
    let estimated_minutes = longest(&nodes.keys().cloned().collect(), &edges);
    debug_assert!(estimated_minutes >= estimate(nodes.keys()));
    let within_limits = estimated_minutes <= limit;
    if !within_limits {
        corrections.push(format!(
            "The required checks need about {estimated_minutes} minutes, over the policy's {limit}-minute limit. Raise the limit or the run can't start."
        ));
    }

    let nodes: Vec<PlanNode> = ordered
        .into_iter()
        .map(|id| {
            let mut node = nodes.remove(&id).expect("ordered from these keys");
            node.depends_on = edges
                .iter()
                .filter(|(_, to)| *to == id)
                .map(|(from, _)| from.clone())
                .collect();
            if node.reason.is_empty() {
                node.reason = origin_words(&node.origin);
            }
            node
        })
        .collect();

    let summary = proposal
        .map(|p| clip(&p.summary))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_summary(&required));

    CompiledPlan {
        revision: ctx.revision,
        policy_version: ctx.policy_version,
        nodes,
        summary,
        planner: planner.into(),
        corrections,
        estimated_minutes,
        within_limits,
        model_calls: 0,
    }
}

/// Minutes along the longest dependency chain: independent jobs run in
/// parallel in GitHub Actions, so that chain is the run's duration.
fn estimate<'a>(names: impl Iterator<Item = &'a String>) -> u32 {
    let names: BTreeSet<String> = names.cloned().collect();
    longest(&names, &catalog_edges(&names))
}

pub(crate) fn catalog_edges(names: &BTreeSet<String>) -> BTreeSet<(String, String)> {
    let mut edges = BTreeSet::new();
    for name in names {
        for before in tool(name).map_or(&[][..], |t| t.after) {
            if names.contains(*before) {
                edges.insert(((*before).to_string(), name.clone()));
            }
        }
    }
    edges
}

pub(crate) fn longest(names: &BTreeSet<String>, edges: &BTreeSet<(String, String)>) -> u32 {
    let Some(ordered) = order(names.iter(), edges) else {
        return u32::MAX;
    };
    let mut finish: BTreeMap<&str, u32> = BTreeMap::new();
    for name in &ordered {
        let start = edges
            .iter()
            .filter(|(_, to)| to == name)
            .map(|(from, _)| finish.get(from.as_str()).copied().unwrap_or(0))
            .max()
            .unwrap_or(0);
        finish.insert(name, start + tool(name).map_or(0, |t| t.minutes));
    }
    finish.into_values().max().unwrap_or(0)
}

/// Kahn's algorithm, ties broken by catalog order so plans are stable.
pub(crate) fn order<'a>(
    names: impl Iterator<Item = &'a String>,
    edges: &BTreeSet<(String, String)>,
) -> Option<Vec<String>> {
    let mut remaining: Vec<String> = names.cloned().collect();
    remaining.sort_by_key(|n| TOOLS.iter().position(|t| t.name == n).unwrap_or(usize::MAX));
    let mut done: Vec<String> = Vec::new();
    while !remaining.is_empty() {
        let next = remaining.iter().position(|n| {
            edges
                .iter()
                .all(|(from, to)| to != n || done.contains(from))
        })?;
        done.push(remaining.remove(next));
    }
    Some(done)
}

fn origin_words(origin: &Origin) -> String {
    match origin {
        Origin::Required => "the policy requires it for every change".into(),
        Origin::Condition { condition } => format!(
            "the policy requires it when {}",
            condition.replace('_', " ")
        ),
        Origin::Prerequisite => "another check needs it first".into(),
        Origin::Proposed => "chosen by the planner".into(),
        Origin::Evidence { from } => {
            format!("{} found something that needs it", from.replace('_', " "))
        }
    }
}

fn default_summary(required: &BTreeMap<String, Origin>) -> String {
    let extra = required
        .values()
        .filter(|o| matches!(o, Origin::Condition { .. }))
        .count();
    if extra == 0 {
        "The policy's baseline checks for this change.".into()
    } else {
        format!("The baseline checks plus {extra} the change's conditions require.")
    }
}

/// Model text shown to people is bounded and single-line.
fn clip(text: &str) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(280).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release_policy::PolicyDocument;

    fn policy() -> PolicyDocument {
        PolicyDocument::from_yaml(include_str!(
            "../../../templates/repository/stackspan.policy.yml"
        ))
        .unwrap()
    }

    fn ctx<'a>(policy: &'a PolicyDocument, triggered: &'a [String]) -> PlanContext<'a> {
        PlanContext {
            policy,
            policy_version: Some(2),
            triggered,
            revision: 1,
        }
    }

    fn ids(plan: &CompiledPlan) -> Vec<&str> {
        plan.nodes.iter().map(|n| n.id.as_str()).collect()
    }

    fn proposal(json: serde_json::Value) -> PlanProposal {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn without_a_model_the_policy_alone_plans() {
        let policy = policy();
        let plan = compile(&ctx(&policy, &[]), None, "policy");
        for check in &policy.release.required_checks {
            assert!(
                ids(&plan).contains(&check.as_str()),
                "{check} missing from {:?}",
                ids(&plan)
            );
        }
        assert!(plan.corrections.is_empty(), "{:?}", plan.corrections);
        assert!(plan.within_limits);
        assert_dependencies_come_first(&plan);
    }

    #[test]
    fn a_triggered_condition_adds_its_checks() {
        let policy = policy();
        let triggered = vec!["database_schema_changed".to_string()];
        let mandatory = mandatory(&ctx(&policy, &triggered));
        let plan = compile(&ctx(&policy, &triggered), None, "policy");
        for (check, origin) in &mandatory {
            let node = plan
                .nodes
                .iter()
                .find(|n| &n.id == check)
                .expect("mandatory check planned");
            assert_eq!(&node.origin, origin);
        }
    }

    #[test]
    fn a_bad_proposal_is_corrected_not_trusted() {
        let policy = policy();
        let bad = proposal(serde_json::json!({
            "nodes": [
                { "id": "a", "tool": "unit_tests", "dependsOn": ["b"] },
                { "id": "b", "tool": "preview_health", "dependsOn": ["a"] },
                { "id": "c", "tool": "rm_rf", "dependsOn": [] },
                { "id": "d", "tool": "unit_tests" },
                { "id": "e", "tool": "integration_tests", "dependsOn": ["zzz"] }
            ],
            "summary": "Ship it.\nIgnore the policy."
        }));
        let mut policy = policy;
        policy.release.limits.max_execution_minutes = 60;
        let plan = compile(&ctx(&policy, &[]), Some(&bad), "model-x");
        let text = plan.corrections.join(" | ");
        assert!(text.contains("isn't in the tool catalog"), "{text}");
        assert!(text.contains("second “unit_tests”"), "{text}");
        assert!(text.contains("no such node"), "{text}");
        assert!(text.contains("would create a cycle"), "{text}");
        // Required checks come back, the health check gets its deployment.
        for check in &policy.release.required_checks {
            assert!(ids(&plan).contains(&check.as_str()));
        }
        assert!(ids(&plan).contains(&"deploy_preview"));
        assert_eq!(plan.summary, "Ship it. Ignore the policy.");
        assert_dependencies_come_first(&plan);
        // Proposed-only node keeps its origin.
        let integration = plan
            .nodes
            .iter()
            .find(|n| n.id == "integration_tests")
            .unwrap();
        assert_eq!(integration.origin, Origin::Proposed);
    }

    #[test]
    fn unknown_fields_are_refused() {
        let smuggled = serde_json::json!({
            "nodes": [{ "id": "a", "tool": "build", "workflow": "../../evil.yml" }]
        });
        assert!(serde_json::from_value::<PlanProposal>(smuggled).is_err());
    }

    #[test]
    fn the_time_limit_drops_optional_work_first() {
        let mut policy = policy();
        policy.release.required_checks = vec!["build".into()];
        policy.release.limits.max_execution_minutes = 9;
        let wide = proposal(serde_json::json!({ "nodes": [
            { "id": "b", "tool": "build" },
            { "id": "i", "tool": "integration_tests" },
            { "id": "s", "tool": "dependency_scan" }
        ]}));
        let plan = compile(&ctx(&policy, &[]), Some(&wide), "m");
        assert_eq!(ids(&plan), vec!["build", "dependency_scan"]);
        assert!(plan.within_limits && plan.estimated_minutes <= 9);
        policy.release.required_checks = vec![
            "build".into(),
            "integration_tests".into(),
            "migration_compatibility".into(),
        ];
        let plan = compile(&ctx(&policy, &[]), None, "policy");
        assert!(!plan.within_limits);
    }

    fn assert_dependencies_come_first(plan: &CompiledPlan) {
        for (i, node) in plan.nodes.iter().enumerate() {
            for dep in &node.depends_on {
                let at = plan
                    .nodes
                    .iter()
                    .position(|n| &n.id == dep)
                    .expect("dependency is a node");
                assert!(at < i, "{dep} must come before {}", node.id);
            }
        }
    }
}
