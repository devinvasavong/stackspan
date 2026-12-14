//! The release policy document (PRD §8, FR-04): its shape, its validation and
//! the catalog of names it may use.
//!
//! The pattern here is "parse, don't validate". A [`PolicyDocument`] is
//! whatever a user or a repository file said. The only way to get a
//! [`ValidatedPolicy`] is [`PolicyDocument::validate`], so any function that
//! takes a `ValidatedPolicy` knows the rules were already checked.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::policy::ReleasePolicy;

/// Checks a policy may require. `deploy_preview` is absent on purpose: it is a
/// step towards `preview_health`, not evidence on its own.
pub const GATEABLE_CHECKS: &[&str] = &[
    "build",
    "unit_tests",
    "dependency_scan",
    "integration_tests",
    "migration_compatibility",
    "data_migration_check",
    "preview_health",
];

/// Change types the deterministic classifier can detect.
pub const CONDITIONS: &[&str] = &[
    "database_schema_changed",
    "checkout_api_changed",
    "dependency_manifest_changed",
];

/// Roles that can approve a release. Only maintainers for the MVP.
pub const APPROVER_ROLES: &[&str] = &["maintainer"];

/// Schema version of the document format (the YAML `version:` key). Separate
/// from the numbered versions Stackspan stores for each saved policy.
pub const SCHEMA_VERSION: u32 = 1;

/// Inclusive bounds for each limit.
pub const LIMIT_BOUNDS: &[(&str, u32, u32)] = &[
    ("max_execution_minutes", 1, 60),
    ("max_plan_revisions", 0, 5),
    ("max_transient_retries_per_node", 0, 3),
    ("max_model_calls", 1, 20),
];

/// A policy as written, before any checks. `deny_unknown_fields` turns a typo
/// such as `requried_checks` into an error instead of a silently ignored key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyDocument {
    pub version: u32,
    pub release: ReleaseRules,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseRules {
    pub environment: String,
    pub required_checks: Vec<String>,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    pub approval: Approval,
    pub limits: Limits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub when: String,
    pub require: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    pub required_for: String,
    pub authorized_role: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub max_execution_minutes: u32,
    pub max_plan_revisions: u32,
    pub max_transient_retries_per_node: u32,
    pub max_model_calls: u32,
}

impl Limits {
    fn get(&self, name: &str) -> u32 {
        match name {
            "max_execution_minutes" => self.max_execution_minutes,
            "max_plan_revisions" => self.max_plan_revisions,
            "max_transient_retries_per_node" => self.max_transient_retries_per_node,
            "max_model_calls" => self.max_model_calls,
            _ => unreachable!("LIMIT_BOUNDS only names fields of Limits"),
        }
    }
}

/// One problem found by validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PolicyIssue {
    /// A stable key the editor uses to mark the field, e.g. `required_checks`,
    /// `conditions.checkout_api_changed` or `limits.max_model_calls`.
    pub field: String,
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The policy can't be saved.
    Error,
    /// The policy works but probably isn't what was meant.
    Warning,
}

/// A policy that passed every rule. Its field is private, so the only way to
/// build one is [`PolicyDocument::validate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ValidatedPolicy(PolicyDocument);

impl ValidatedPolicy {
    pub fn document(&self) -> &PolicyDocument {
        &self.0
    }

    /// The checks the release gate must see for this policy version, for
    /// [`crate::policy::evaluate_release`].
    pub fn release_gate(&self, policy_version: u32) -> ReleasePolicy {
        ReleasePolicy {
            version: policy_version,
            required_checks: self.0.release.required_checks.clone(),
        }
    }
}

/// What [`PolicyDocument::validate`] returns: the policy if it has no errors,
/// and every issue either way, so warnings still reach the user.
#[derive(Debug, Clone)]
pub struct Validation {
    pub policy: Option<ValidatedPolicy>,
    pub issues: Vec<PolicyIssue>,
}

impl PolicyDocument {
    /// The PRD §8 example: a safe starting point when a repository has none.
    pub fn starter() -> Self {
        Self {
            version: SCHEMA_VERSION,
            release: ReleaseRules {
                environment: "preview".into(),
                required_checks: ["build", "unit_tests", "dependency_scan", "preview_health"]
                    .map(String::from)
                    .to_vec(),
                conditions: vec![
                    Condition {
                        when: "database_schema_changed".into(),
                        require: vec!["migration_compatibility".into(), "integration_tests".into()],
                    },
                    Condition {
                        when: "checkout_api_changed".into(),
                        require: vec!["integration_tests".into()],
                    },
                ],
                approval: Approval {
                    required_for: "release_ready".into(),
                    authorized_role: "maintainer".into(),
                },
                limits: Limits {
                    max_execution_minutes: 15,
                    max_plan_revisions: 3,
                    max_transient_retries_per_node: 1,
                    max_model_calls: 8,
                },
            },
        }
    }

    /// Reads `stackspan.policy.yml`. The file comes from a repository, so it is
    /// untrusted: the parser never panics, and the result still has to pass
    /// [`validate`](Self::validate).
    pub fn from_yaml(text: &str) -> Result<Self, String> {
        serde_saphyr::from_str(text).map_err(|error| error.to_string())
    }

    /// Checks every rule and collects all problems instead of stopping at the
    /// first, so the editor can mark every field at once.
    pub fn validate(self) -> Validation {
        let mut issues = Vec::new();
        let mut error = |field: &str, message: String| {
            issues.push(PolicyIssue {
                field: field.to_owned(),
                severity: Severity::Error,
                message,
            })
        };
        let rules = &self.release;

        if self.version != SCHEMA_VERSION {
            error(
                "version",
                format!("Policy format version must be {SCHEMA_VERSION}."),
            );
        }
        if rules.environment != "preview" {
            error(
                "environment",
                "Only the preview environment is supported.".into(),
            );
        }

        // Required checks: present, known, unique, and always including build.
        if rules.required_checks.is_empty() {
            error("required_checks", "Require at least one check.".into());
        }
        for check in unknown(&rules.required_checks, GATEABLE_CHECKS) {
            error(
                "required_checks",
                format!("{check} is not a check Stackspan can require."),
            );
        }
        for check in duplicates(&rules.required_checks) {
            error(
                "required_checks",
                format!("{check} is listed more than once."),
            );
        }
        if !rules.required_checks.iter().any(|c| c == "build") {
            error(
                "required_checks",
                "build must stay required: every other check depends on it.".into(),
            );
        }

        // Conditions: known change types, each once, each requiring known checks.
        let whens: Vec<String> = rules.conditions.iter().map(|c| c.when.clone()).collect();
        for when in duplicates(&whens) {
            error(
                &format!("conditions.{when}"),
                format!("{when} has more than one rule."),
            );
        }
        for condition in &rules.conditions {
            let field = format!("conditions.{}", condition.when);
            if !CONDITIONS.contains(&condition.when.as_str()) {
                error(
                    &field,
                    format!("{} is not a change Stackspan can detect.", condition.when),
                );
            }
            if condition.require.is_empty() {
                error(
                    &field,
                    format!("{} must require at least one check.", condition.when),
                );
            }
            for check in unknown(&condition.require, GATEABLE_CHECKS) {
                error(
                    &field,
                    format!("{check} is not a check Stackspan can require."),
                );
            }
            for check in duplicates(&condition.require) {
                error(&field, format!("{check} is listed more than once."));
            }
        }

        if rules.approval.required_for != "release_ready" {
            error(
                "approval.required_for",
                "Approval is required for release_ready.".into(),
            );
        }
        if !APPROVER_ROLES.contains(&rules.approval.authorized_role.as_str()) {
            error(
                "approval.authorized_role",
                format!(
                    "{} is not a supported approver role.",
                    rules.approval.authorized_role
                ),
            );
        }

        for &(name, min, max) in LIMIT_BOUNDS {
            let value = rules.limits.get(name);
            if !(min..=max).contains(&value) {
                error(
                    &format!("limits.{name}"),
                    format!("Must be between {min} and {max}."),
                );
            }
        }

        // Warnings: allowed, but almost certainly not what was meant.
        let required: BTreeSet<&str> = rules.required_checks.iter().map(String::as_str).collect();
        for condition in &rules.conditions {
            let redundant: Vec<&str> = condition
                .require
                .iter()
                .map(String::as_str)
                .filter(|check| required.contains(check))
                .collect();
            if !redundant.is_empty() && redundant.len() == condition.require.len() {
                issues.push(PolicyIssue {
                    field: format!("conditions.{}", condition.when),
                    severity: Severity::Warning,
                    message: format!(
                        "Has no effect: {} already required for every change.",
                        redundant.join(", ")
                    ),
                });
            }
        }

        let has_errors = issues.iter().any(|i| i.severity == Severity::Error);
        Validation {
            policy: (!has_errors).then_some(ValidatedPolicy(self)),
            issues,
        }
    }
}

/// Items not in `allowed`, in order, each once.
fn unknown<'a>(items: &'a [String], allowed: &[&str]) -> Vec<&'a str> {
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(String::as_str)
        .filter(|item| !allowed.contains(item) && seen.insert(*item))
        .collect()
}

/// Items that appear more than once, each reported once.
fn duplicates(items: &[String]) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    let mut reported = BTreeSet::new();
    items
        .iter()
        .map(String::as_str)
        .filter(|item| !seen.insert(*item) && reported.insert(*item))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors(validation: &Validation) -> Vec<(&str, &str)> {
        validation
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| (i.field.as_str(), i.message.as_str()))
            .collect()
    }

    #[test]
    fn the_starter_policy_is_valid() {
        let validation = PolicyDocument::starter().validate();
        assert!(validation.policy.is_some(), "{:?}", validation.issues);
        assert!(validation.issues.is_empty());
    }

    #[test]
    fn the_repository_template_parses_and_validates() {
        let text = include_str!("../../../templates/repository/stackspan.policy.yml");
        let document = PolicyDocument::from_yaml(text).unwrap();
        assert_eq!(document, PolicyDocument::starter());
    }

    #[test]
    fn rejects_unknown_fields_in_yaml() {
        let text = include_str!("../../../templates/repository/stackspan.policy.yml")
            .replace("required_checks:", "requried_checks:");
        assert!(PolicyDocument::from_yaml(&text).is_err());
    }

    #[test]
    fn build_must_stay_required() {
        let mut document = PolicyDocument::starter();
        document.release.required_checks.retain(|c| c != "build");
        let validation = document.validate();
        assert!(validation.policy.is_none());
        assert!(
            errors(&validation)
                .iter()
                .any(|(field, _)| *field == "required_checks")
        );
    }

    #[test]
    fn reports_every_problem_at_once() {
        let mut document = PolicyDocument::starter();
        document
            .release
            .required_checks
            .push("deploy_preview".into());
        document.release.required_checks.push("unit_tests".into());
        document.release.conditions.push(Condition {
            when: "moon_phase_changed".into(),
            require: vec![],
        });
        document.release.approval.authorized_role = "anyone".into();
        document.release.limits.max_model_calls = 0;

        let validation = document.validate();
        let fields: BTreeSet<&str> = errors(&validation).iter().map(|(f, _)| *f).collect();
        assert_eq!(
            fields,
            BTreeSet::from([
                "required_checks",
                "conditions.moon_phase_changed",
                "approval.authorized_role",
                "limits.max_model_calls",
            ])
        );
    }

    #[test]
    fn duplicate_conditions_are_errors() {
        let mut document = PolicyDocument::starter();
        let copy = document.release.conditions[0].clone();
        document.release.conditions.push(copy);
        assert!(document.validate().policy.is_none());
    }

    #[test]
    fn redundant_conditions_are_warnings_not_errors() {
        let mut document = PolicyDocument::starter();
        document
            .release
            .required_checks
            .push("integration_tests".into());
        let validation = document.validate();
        assert!(validation.policy.is_some());
        let warning = &validation.issues[0];
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(warning.field, "conditions.checkout_api_changed");
    }

    #[test]
    fn a_validated_policy_feeds_the_release_gate() {
        let validated = PolicyDocument::starter().validate().policy.unwrap();
        let gate = validated.release_gate(4);
        assert_eq!(gate.version, 4);
        assert_eq!(gate.required_checks.len(), 4);
    }
}
