use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleasePolicy {
    pub version: u32,
    pub required_checks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckEvidence {
    pub check_id: String,
    pub commit_sha: String,
    pub policy_version: u32,
    pub conclusion: CheckConclusion,
    pub verified: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckConclusion {
    Passed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GateEvaluation {
    pub ready: bool,
    pub blockers: Vec<GateBlocker>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GateBlocker {
    pub check_id: Option<String>,
    pub reason: BlockReason,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlockReason {
    InvalidPolicy,
    MissingEvidence,
    ConflictingEvidence,
    StaleEvidence,
    UnverifiedEvidence,
    FailedCheck,
}

pub fn evaluate_release(
    policy: &ReleasePolicy,
    commit_sha: &str,
    evidence: &[CheckEvidence],
) -> GateEvaluation {
    if policy.version == 0
        || policy.required_checks.iter().any(String::is_empty)
        || policy.required_checks.iter().collect::<BTreeSet<_>>().len()
            != policy.required_checks.len()
    {
        return blocked(None, BlockReason::InvalidPolicy);
    }

    let evidence_by_check = evidence.iter().fold(
        BTreeMap::<&str, Vec<&CheckEvidence>>::new(),
        |mut grouped, item| {
            grouped.entry(&item.check_id).or_default().push(item);
            grouped
        },
    );

    let mut blockers = Vec::new();
    for check_id in &policy.required_checks {
        let Some(matching) = evidence_by_check.get(check_id.as_str()) else {
            blockers.push(GateBlocker {
                check_id: Some(check_id.clone()),
                reason: BlockReason::MissingEvidence,
            });
            continue;
        };

        let reason = match matching.as_slice() {
            [item] if item.commit_sha != commit_sha || item.policy_version != policy.version => {
                Some(BlockReason::StaleEvidence)
            }
            [item] if !item.verified => Some(BlockReason::UnverifiedEvidence),
            [item] if item.conclusion == CheckConclusion::Failed => Some(BlockReason::FailedCheck),
            [_] => None,
            _ => Some(BlockReason::ConflictingEvidence),
        };

        if let Some(reason) = reason {
            blockers.push(GateBlocker {
                check_id: Some(check_id.clone()),
                reason,
            });
        }
    }

    GateEvaluation {
        ready: blockers.is_empty(),
        blockers,
    }
}

fn blocked(check_id: Option<String>, reason: BlockReason) -> GateEvaluation {
    GateEvaluation {
        ready: false,
        blockers: vec![GateBlocker { check_id, reason }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> ReleasePolicy {
        ReleasePolicy {
            version: 3,
            required_checks: vec!["build".into(), "unit_tests".into()],
        }
    }

    fn evidence(check_id: &str) -> CheckEvidence {
        CheckEvidence {
            check_id: check_id.into(),
            commit_sha: "abc123".into(),
            policy_version: 3,
            conclusion: CheckConclusion::Passed,
            verified: true,
        }
    }

    #[test]
    fn passes_only_when_every_required_check_has_current_verified_evidence() {
        let result = evaluate_release(
            &policy(),
            "abc123",
            &[evidence("build"), evidence("unit_tests")],
        );

        assert!(result.ready);
        assert!(result.blockers.is_empty());
    }

    #[test]
    fn blocks_missing_failed_and_stale_evidence() {
        let mut failed = evidence("build");
        failed.conclusion = CheckConclusion::Failed;
        let mut stale = evidence("unit_tests");
        stale.commit_sha = "old-sha".into();

        let result = evaluate_release(&policy(), "abc123", &[failed, stale]);

        assert!(!result.ready);
        assert_eq!(
            result.blockers,
            vec![
                GateBlocker {
                    check_id: Some("build".into()),
                    reason: BlockReason::FailedCheck,
                },
                GateBlocker {
                    check_id: Some("unit_tests".into()),
                    reason: BlockReason::StaleEvidence,
                },
            ]
        );
    }

    #[test]
    fn blocks_unverified_and_ambiguous_evidence() {
        let mut unverified = evidence("build");
        unverified.verified = false;

        let result = evaluate_release(
            &policy(),
            "abc123",
            &[unverified, evidence("unit_tests"), evidence("unit_tests")],
        );

        assert_eq!(
            result.blockers,
            vec![
                GateBlocker {
                    check_id: Some("build".into()),
                    reason: BlockReason::UnverifiedEvidence,
                },
                GateBlocker {
                    check_id: Some("unit_tests".into()),
                    reason: BlockReason::ConflictingEvidence,
                },
            ]
        );
    }

    #[test]
    fn rejects_invalid_policy_before_evaluating_evidence() {
        let invalid = ReleasePolicy {
            version: 0,
            required_checks: vec!["build".into(), "build".into()],
        };

        let result = evaluate_release(&invalid, "abc123", &[]);

        assert_eq!(
            result.blockers,
            vec![GateBlocker {
                check_id: None,
                reason: BlockReason::InvalidPolicy,
            }]
        );
    }
}
