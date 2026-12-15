//! The run's audit history (PRD FR-15): what was requested, what was
//! permitted or refused, who asked, and what the tools and the policy said.
//!
//! Events are saved with the run, in the same conditional write as the change
//! they describe, so the history can't disagree with the run. Most are
//! derived by comparing the run before and after a save ([`record`]), so a
//! new code path that changes a run is audited without remembering to.
//! Refused requests change nothing else and are appended on their own
//! ([`crate::store::Store::append_event`]).

use serde::{Deserialize, Serialize};
use stackspan_core::dispatch::JobStatus;
use stackspan_core::failure::FailureClass;

use crate::store::StoredRun;

/// Most events kept per run; the oldest go first. A run has a few dozen.
pub const EVENT_LIMIT: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEvent {
    /// Seconds since 1970.
    pub at: u64,
    /// The GitHub login that caused it; `None` for Stackspan itself or a
    /// GitHub event.
    pub actor: Option<String>,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventKind {
    /// A pull request event started the run.
    Started {
        trigger: String,
        head_sha: String,
    },
    Analyzed {
        files: u64,
        conditions: Vec<String>,
    },
    AnalysisFailed {
        reason: String,
    },
    Planned {
        revision: u32,
        policy_version: Option<u32>,
        planner: String,
        checks: Vec<String>,
        corrections: usize,
    },
    PlanRevised {
        revision: u32,
        added: Vec<String>,
        from: String,
        reason: String,
    },
    /// A result called for more checking than the policy's limits allow.
    RevisionRefused {
        from: String,
        reason: String,
    },
    Dispatched {
        node: String,
        attempt: u32,
        workflow_run_id: Option<u64>,
    },
    DispatchFailed {
        node: String,
        attempt: u32,
        reason: String,
    },
    Result {
        node: String,
        attempt: u32,
        status: JobStatus,
        class: Option<FailureClass>,
        step: Option<String>,
        workflow_run_id: Option<u64>,
    },
    /// Another attempt was asked for: by the policy (no actor) or a person.
    RetryRequested {
        node: String,
        attempt: u32,
    },
    GateEvaluated {
        ready: bool,
        policy_version: Option<u32>,
        blockers: usize,
    },
    Decided {
        approved: bool,
        manifest_digest: Option<String>,
    },
    /// The approval's manifest was stored in the S3 evidence bucket.
    ManifestArchived {
        bucket: String,
        key: String,
    },
    /// A person asked for something and was refused.
    Refused {
        action: String,
        reason: String,
    },
    Superseded {
        by_run: String,
    },
    /// The repository was at its concurrency limit, so the run waits.
    Waiting {
        reason: String,
    },
    /// An operational limit stopped the run (FR-17).
    LimitReached {
        limit: crate::limits::LimitKind,
        reason: String,
    },
}

impl RunEvent {
    pub fn new(at: u64, actor: Option<String>, kind: EventKind) -> Self {
        Self { at, actor, kind }
    }
}

/// Appends what changed between `before` and `after` to `after.events`.
pub fn record(before: &StoredRun, after: &mut StoredRun, at: u64) {
    let mut events = Vec::new();
    let mut push = |actor: Option<String>, kind| events.push(RunEvent::new(at, actor, kind));

    if before.analysis.is_none()
        && let Some(analysis) = &after.analysis
    {
        push(
            None,
            EventKind::Analyzed {
                files: analysis.total_files,
                conditions: analysis.triggered(),
            },
        );
    }
    if let Some(reason) = &after.analysis_error
        && before.analysis_error.as_ref() != Some(reason)
    {
        push(
            None,
            EventKind::AnalysisFailed {
                reason: reason.clone(),
            },
        );
    }
    if before.plan.is_none()
        && let Some(plan) = &after.plan
    {
        push(
            None,
            EventKind::Planned {
                revision: plan.revision,
                policy_version: plan.policy_version,
                planner: plan.planner.clone(),
                checks: plan.nodes.iter().map(|n| n.id.clone()).collect(),
                corrections: plan.corrections.len(),
            },
        );
    }
    for revision in after.revisions.iter().skip(before.revisions.len()) {
        push(
            None,
            if revision.added.is_empty() {
                EventKind::RevisionRefused {
                    from: revision.evidence_node.clone(),
                    reason: revision.reason.clone(),
                }
            } else {
                EventKind::PlanRevised {
                    revision: revision.revision,
                    added: revision.added.clone(),
                    from: revision.evidence_node.clone(),
                    reason: revision.reason.clone(),
                }
            },
        );
    }
    for job in &after.jobs {
        let old = before
            .jobs
            .iter()
            .find(|j| j.node_id == job.node_id && j.attempt == job.attempt);
        match (old.map(|j| j.status), job.status) {
            (None, JobStatus::Dispatched) => push(
                None,
                EventKind::Dispatched {
                    node: job.node_id.clone(),
                    attempt: job.attempt,
                    workflow_run_id: job.workflow_run_id,
                },
            ),
            (None, JobStatus::DispatchFailed) => push(
                None,
                EventKind::DispatchFailed {
                    node: job.node_id.clone(),
                    attempt: job.attempt,
                    reason: job.error.clone().unwrap_or_default(),
                },
            ),
            (Some(JobStatus::Dispatched), status) if status != JobStatus::Dispatched => push(
                None,
                EventKind::Result {
                    node: job.node_id.clone(),
                    attempt: job.attempt,
                    status,
                    class: job.failure.as_ref().map(|f| f.class),
                    step: job.failure.as_ref().and_then(|f| f.step.clone()),
                    workflow_run_id: job.workflow_run_id,
                },
            ),
            _ => {}
        }
        let was_retrying = old
            .and_then(|j| j.failure.as_ref())
            .is_some_and(|f| f.retry);
        if let Some(failure) = &job.failure
            && failure.retry
            && !was_retrying
        {
            push(
                failure.retried_by.clone(),
                EventKind::RetryRequested {
                    node: job.node_id.clone(),
                    attempt: job.attempt + 1,
                },
            );
        }
    }
    if before.waiting.is_none()
        && let Some(waiting) = &after.waiting
    {
        push(
            None,
            EventKind::Waiting {
                reason: waiting.reason.clone(),
            },
        );
    }
    if before.limit.is_none()
        && let Some(hit) = &after.limit
    {
        push(
            None,
            EventKind::LimitReached {
                limit: hit.kind,
                reason: hit.message.clone(),
            },
        );
    }
    if let Some(gate) = &after.gate
        && before.gate.as_ref().map(|g| g.evaluated_at) != Some(gate.evaluated_at)
    {
        push(
            None,
            EventKind::GateEvaluated {
                ready: gate.ready,
                policy_version: gate.policy_version,
                blockers: gate.blockers.len()
                    + gate.checks.iter().filter(|c| c.blocker.is_some()).count(),
            },
        );
    }
    if before.decision.is_none()
        && let Some(decision) = &after.decision
    {
        push(
            Some(decision.by.clone()),
            EventKind::Decided {
                approved: decision.approved,
                manifest_digest: decision.manifest_digest.clone(),
            },
        );
    }
    if let Some(archive) = after.decision.as_ref().and_then(|d| d.archive.as_ref())
        && before
            .decision
            .as_ref()
            .and_then(|d| d.archive.as_ref())
            .is_none()
    {
        push(
            None,
            EventKind::ManifestArchived {
                bucket: archive.bucket.clone(),
                key: archive.key.clone(),
            },
        );
    }
    if before.superseded_by.is_none()
        && let Some(by_run) = &after.superseded_by
    {
        push(
            None,
            EventKind::Superseded {
                by_run: by_run.clone(),
            },
        );
    }
    append(after, events);
}

/// Adds `events`, dropping the oldest past [`EVENT_LIMIT`].
pub fn append(run: &mut StoredRun, events: Vec<RunEvent>) {
    run.events.extend(events);
    let excess = run.events.len().saturating_sub(EVENT_LIMIT);
    run.events.drain(..excess);
}
