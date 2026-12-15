//! Stackspan's saved state for each repository:
//! - release policy versions (FR-04: immutable, numbered versions);
//! - the preview target (onboarding step 4, FR-12).
//!
//! Two backends behind one type, chosen at startup:
//! - DynamoDB, when `APP_STATE_TABLE` names a table (the one Terraform creates,
//!   or AWS Emulator in development). Versions survive restarts and are shared
//!   by every Lambda instance.
//! - Memory, otherwise. Lost on restart; fine for tests and a quick local run.
//!
//! Both enforce the same rules: versions count up from 1, are never changed,
//! and a save based on an outdated version is refused.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::types::AttributeValue;
use serde::{Deserialize, Serialize};
use stackspan_core::preview_target::{PreviewTarget, PreviewTargetInput};
use stackspan_core::release_policy::{PolicyDocument, ValidatedPolicy};

use crate::pr_check::PostedCheck;
use crate::webhook::PullRequestEvent;
use stackspan_core::change_analysis::ChangeAnalysis;
use stackspan_core::dispatch::Job;
use stackspan_core::plan::CompiledPlan;

/// One saved version. Never changed after it is created.
///
/// It holds the document rather than a `ValidatedPolicy`: it was valid when it
/// was saved, and whatever uses it later validates it again against the rules
/// of that day.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoredPolicy {
    pub version: u32,
    pub created_by: String,
    /// Seconds since 1970.
    pub created_at: u64,
    pub policy: PolicyDocument,
}

/// The repository's preview target. Replaced as a whole when it changes; each
/// run records the target it used, so a change never rewrites history.
///
/// It holds the input fields; whatever uses it validates them again, against
/// the repository's current default branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredTarget {
    pub target: PreviewTargetInput,
    pub updated_by: String,
    /// Seconds since 1970.
    pub updated_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Someone else saved first. `current` is the newest version now.
    Conflict { current: Option<u32> },
    /// The database could not be reached or returned something unexpected.
    /// The details go to the log, not to the browser.
    Unavailable,
}

// One Store per process, so the size difference between variants costs nothing.
#[allow(clippy::large_enum_variant)]
pub enum Store {
    Memory(MemoryStore),
    DynamoDb(DynamoStore),
}

impl Default for Store {
    fn default() -> Self {
        Self::Memory(MemoryStore::default())
    }
}

impl Store {
    /// Chooses the backend from the environment.
    ///
    /// - On Lambda: DynamoDB, and `APP_STATE_TABLE` is required (each instance
    ///   would otherwise keep its own versions). The function role supplies
    ///   credentials; Terraform creates the table.
    /// - Locally: DynamoDB only when `APP_STATE_TABLE` is set *and* the DynamoDB
    ///   endpoint is on this machine, as `scripts/with-local-aws.sh` sets it for
    ///   AWS Emulator. A local run never reaches real AWS by accident. The table
    ///   is created if it is missing, because the emulator forgets everything
    ///   when it stops. If any of that fails, versions are kept in memory and
    ///   the log says why, so the API still starts.
    pub async fn from_env(on_lambda: bool) -> Result<Self, &'static str> {
        let table = std::env::var("APP_STATE_TABLE")
            .ok()
            .filter(|t| !t.is_empty());
        if on_lambda {
            let table = table.ok_or("APP_STATE_TABLE must be set on Lambda")?;
            let config = aws_config::load_from_env().await;
            return Ok(Self::DynamoDb(DynamoStore::new(
                Client::new(&config),
                table,
            )));
        }

        let Some(table) = table else {
            println!("policy versions: in memory (set APP_STATE_TABLE to keep them)");
            return Ok(Self::default());
        };
        let endpoint = std::env::var("AWS_ENDPOINT_URL_DYNAMODB")
            .or_else(|_| std::env::var("AWS_ENDPOINT_URL"))
            .ok();
        let Some(endpoint) = endpoint.filter(|url| is_loopback(url)) else {
            println!(
                "policy versions: in memory. APP_STATE_TABLE is set, but no local DynamoDB \
                 endpoint is: start the API with scripts/with-local-aws.sh to use AWS Emulator"
            );
            return Ok(Self::default());
        };

        let config = aws_config::load_from_env().await;
        let store = DynamoStore::local(Client::new(&config), table);
        match store.ensure_table().await {
            Ok(_) => {
                println!(
                    "policy versions: DynamoDB table {} at {endpoint}",
                    store.table
                );
                Ok(Self::DynamoDb(store))
            }
            Err(()) => {
                println!(
                    "policy versions: in memory, because {endpoint} could not be used (see above)"
                );
                Ok(Self::default())
            }
        }
    }

    /// Every version of a repository's policy, newest first.
    pub async fn list(&self, repository_id: u64) -> Result<Vec<StoredPolicy>, StoreError> {
        match self {
            Self::Memory(store) => Ok(store.list(repository_id)),
            Self::DynamoDb(store) => store.list(repository_id).await,
        }
    }

    /// Saves `policy` as the next version.
    ///
    /// `expected_current` is the version the editor started from (`None` for
    /// the first). If another save landed in between, this one is refused
    /// instead of silently replacing it.
    pub async fn create(
        &self,
        repository_id: u64,
        expected_current: Option<u32>,
        policy: ValidatedPolicy,
        created_by: String,
    ) -> Result<StoredPolicy, StoreError> {
        let next = |version: Option<u32>| StoredPolicy {
            version: version.unwrap_or(0) + 1,
            created_by: created_by.clone(),
            created_at: now(),
            policy: policy.document().clone(),
        };
        match self {
            Self::Memory(store) => store.create(repository_id, expected_current, next),
            Self::DynamoDb(store) => store.create(repository_id, expected_current, next).await,
        }
    }
}

impl Store {
    pub async fn preview_target(
        &self,
        repository_id: u64,
    ) -> Result<Option<StoredTarget>, StoreError> {
        match self {
            Self::Memory(store) => Ok(store.targets().get(&repository_id).cloned()),
            Self::DynamoDb(store) => store.preview_target(repository_id).await,
        }
    }

    /// Saves `target` for the repository, replacing the previous one.
    pub async fn save_preview_target(
        &self,
        repository_id: u64,
        target: &PreviewTarget,
        updated_by: String,
    ) -> Result<StoredTarget, StoreError> {
        let stored = StoredTarget {
            target: target.input().clone(),
            updated_by,
            updated_at: now(),
        };
        match self {
            Self::Memory(store) => {
                store.targets().insert(repository_id, stored.clone());
                Ok(stored)
            }
            Self::DynamoDb(store) => store.save_preview_target(repository_id, stored).await,
        }
    }
}

/// The newest pull request event for a repository, as connect step 5 shows it.
#[derive(Debug, Clone, Serialize)]
pub struct ReceivedEvent {
    pub event: PullRequestEvent,
    /// Seconds since 1970.
    pub received_at: u64,
    /// The pull request's previous head commit, when this event replaced it.
    pub superseded: Option<String>,
    /// The run for `event.head_sha`: new, or the existing one for that commit.
    pub run_id: String,
    /// Whether this event created `run_id` (and so needs an analysis).
    #[serde(skip)]
    pub new_run: bool,
}

/// Most runs one list returns.
pub const RUN_PAGE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// Waiting for change analysis (FR-03).
    Queued,
    /// Change analysis finished; waiting for a plan (FR-05).
    Analyzed,
    /// Change analysis couldn't run; `analysis_error` says why. Can be retried.
    AnalysisFailed,
    /// A compiled plan is ready to dispatch.
    Planned,
    /// Being dispatched right now; claimed so no two dispatches overlap.
    Dispatching,
    /// Jobs are running in GitHub Actions.
    Executing,
    /// No job could be started; `dispatch_error` says why. Can be retried.
    DispatchFailed,
    /// Every planned check succeeded, by GitHub's own results (FR-08). Runs
    /// settled before the release gate existed; a decision re-evaluates them.
    ChecksPassed,
    /// Nothing more can run, and some check failed or didn't count.
    ChecksFailed,
    /// The checks passed and the release gate is satisfied (FR-11); waiting
    /// for a maintainer's decision (FR-13).
    AwaitingApproval,
    /// The planned checks passed, but the release gate found something the
    /// policy requires that they don't cover. `gate` says what.
    Blocked,
    /// A maintainer approved; `decision` holds the evidence manifest (FR-14).
    ReleaseReady,
    /// A maintainer rejected it.
    Rejected,
    /// An operational limit stopped it (FR-17); `limit` says which.
    LimitReached,
    /// A newer commit on the same pull request replaced this one.
    Superseded,
}

/// A run: one pull request head commit to analyze, plan and check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredRun {
    /// `<milliseconds since 1970, 13 digits>-<first 7 of the commit>`, so ids
    /// sort by arrival even within one second.
    pub id: String,
    pub repository_id: u64,
    pub repository: String,
    pub number: u64,
    pub title: String,
    pub head_sha: String,
    /// The head before the push that started this run (`synchronize` only).
    #[serde(default)]
    pub before_sha: Option<String>,
    pub head_ref: String,
    pub sender: String,
    /// The pull request action that started it, such as `opened`.
    pub trigger: String,
    pub status: RunState,
    /// Seconds since 1970.
    pub created_at: u64,
    pub superseded_by: Option<String>,
    #[serde(default)]
    pub installation_id: u64,
    #[serde(default)]
    pub analysis: Option<ChangeAnalysis>,
    #[serde(default)]
    pub analysis_error: Option<String>,
    #[serde(default)]
    pub plan: Option<CompiledPlan>,
    /// The repository's default branch when the run started.
    #[serde(default)]
    pub base_ref: String,
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub dispatch_error: Option<String>,
    /// Why the latest attempt to read results from GitHub didn't work.
    #[serde(default)]
    pub collect_error: Option<String>,
    /// Every plan revision after the first, and why (FR-09).
    #[serde(default)]
    pub revisions: Vec<stackspan_core::replan::Revision>,
    /// Who is dispatching, while `Dispatching` (see dispatcher.rs).
    #[serde(default)]
    pub dispatch_claim: Option<DispatchClaim>,
    /// The release gate's latest verdict, once the checks settled (FR-11).
    #[serde(default)]
    pub gate: Option<stackspan_core::release::Gate>,
    /// A maintainer's approval or rejection (FR-13).
    #[serde(default)]
    pub decision: Option<Decision>,
    /// The audit history, oldest first (FR-15; see audit.rs).
    #[serde(default)]
    pub events: Vec<crate::audit::RunEvent>,
    /// While `Planned`: why it hasn't started (FR-17).
    #[serde(default)]
    pub waiting: Option<crate::limits::Waiting>,
    /// When `LimitReached`: the limit that stopped it.
    #[serde(default)]
    pub limit: Option<crate::limits::LimitHit>,
    /// Bumped by every `transition`, which saves only if nobody else saved
    /// in between: a run can return to the same status (executing →
    /// dispatching → executing), so the status alone can't detect that.
    #[serde(default)]
    pub version: u64,
}

/// A maintainer's decision on a run, bound to exactly what they saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub approved: bool,
    /// GitHub login.
    pub by: String,
    /// Seconds since 1970.
    pub at: u64,
    pub note: Option<String>,
    pub binding: stackspan_core::release::Binding,
    /// The release-ready record, for an approval.
    pub manifest: Option<stackspan_core::release::Manifest>,
    /// `sha256:…` of the manifest as served, for an approval.
    pub manifest_digest: Option<String>,
    /// Where the manifest was stored in the evidence bucket, once it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<crate::evidence::ManifestArchive>,
}

/// A dispatch in progress. Only the claim's holder may finish it; a claim
/// older than `dispatcher::CLAIM_LEASE_SECONDS` belongs to a dispatch that
/// died, and the next dispatch takes over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchClaim {
    pub id: String,
    /// Seconds since 1970.
    pub at: u64,
    /// Set when this claim took over a dead one: GitHub may already be
    /// running some of the checks that dispatch started.
    #[serde(default)]
    pub recovers: bool,
}

impl StoredRun {
    fn start(event: &PullRequestEvent, created_at: u64) -> Self {
        Self {
            id: format!("{:013}-{}", now_millis(), &event.head_sha[..7]),
            repository_id: event.repository_id,
            repository: event.repository.clone(),
            number: event.number,
            title: event.title.clone(),
            head_sha: event.head_sha.clone(),
            before_sha: event.before_sha.clone(),
            head_ref: event.head_ref.clone(),
            sender: event.sender.clone(),
            trigger: event.action.clone(),
            status: RunState::Queued,
            created_at,
            superseded_by: None,
            installation_id: event.installation_id,
            analysis: None,
            analysis_error: None,
            plan: None,
            base_ref: event.default_branch.clone(),
            jobs: Vec::new(),
            dispatch_error: None,
            collect_error: None,
            revisions: Vec::new(),
            dispatch_claim: None,
            gate: None,
            decision: None,
            events: vec![crate::audit::RunEvent::new(
                created_at,
                Some(event.sender.clone()),
                crate::audit::EventKind::Started {
                    trigger: event.action.clone(),
                    head_sha: event.head_sha.clone(),
                },
            )],
            waiting: None,
            limit: None,
            version: 0,
        }
    }
}

/// Run ids as `StoredRun::start` makes them; anything else is never looked up.
pub fn is_run_id(id: &str) -> bool {
    id.len() == 21
        && id.as_bytes()[13] == b'-'
        && id[..13].bytes().all(|b| b.is_ascii_digit())
        && id[14..]
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// How long a delivery id is remembered. GitHub redelivers within hours.
const DELIVERY_TTL_SECONDS: u64 = 7 * 24 * 60 * 60;

impl Store {
    /// Remembers a webhook delivery id. `false` when it was seen before, so
    /// a redelivered event is acknowledged without being applied twice.
    pub async fn record_delivery(&self, delivery_id: &str) -> Result<bool, StoreError> {
        match self {
            Self::Memory(store) => Ok(store
                .deliveries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(delivery_id.to_owned())),
            Self::DynamoDb(store) => store.record_delivery(delivery_id).await,
        }
    }

    /// Makes `event.head_sha` the pull request's current commit. A new head
    /// commit creates a queued run and supersedes the run of the commit it
    /// replaced; the same commit again (reopened, ready for review) keeps its
    /// run. Also becomes the repository's newest event.
    pub async fn record_pull_request(
        &self,
        event: PullRequestEvent,
    ) -> Result<ReceivedEvent, StoreError> {
        match self {
            Self::Memory(store) => Ok(store.record_pull_request(event)),
            Self::DynamoDb(store) => store.record_pull_request(event).await,
        }
    }

    /// The repository's runs, newest first (at most `RUN_PAGE`).
    pub async fn runs(&self, repository_id: u64) -> Result<Vec<StoredRun>, StoreError> {
        match self {
            Self::Memory(store) => {
                let runs = store.runs.lock().unwrap_or_else(PoisonError::into_inner);
                let mut list = runs.get(&repository_id).cloned().unwrap_or_default();
                list.reverse();
                list.truncate(RUN_PAGE);
                Ok(list)
            }
            Self::DynamoDb(store) => store.runs(repository_id).await,
        }
    }

    /// Saves an analysis outcome on a run that is still waiting for one.
    /// A superseded run is returned unchanged. `None` when there's no such run.
    pub async fn finish_analysis(
        &self,
        repository_id: u64,
        run_id: &str,
        outcome: Result<ChangeAnalysis, String>,
    ) -> Result<Option<StoredRun>, StoreError> {
        match self {
            Self::Memory(store) => {
                let mut runs = store.runs.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(run) = runs
                    .get_mut(&repository_id)
                    .and_then(|list| list.iter_mut().find(|run| run.id == run_id))
                else {
                    return Ok(None);
                };
                if ANALYZABLE.contains(&run.status) {
                    apply_analysis(run, &outcome);
                }
                Ok(Some(run.clone()))
            }
            Self::DynamoDb(store) => store.finish_analysis(repository_id, run_id, &outcome).await,
        }
    }

    /// Saves a plan on a run that is analyzed and not yet planned. Any other
    /// run (superseded, already planned) is returned unchanged.
    pub async fn finish_plan(
        &self,
        repository_id: u64,
        run_id: &str,
        plan: CompiledPlan,
    ) -> Result<Option<StoredRun>, StoreError> {
        match self {
            Self::Memory(store) => {
                let mut runs = store.runs.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(run) = runs
                    .get_mut(&repository_id)
                    .and_then(|list| list.iter_mut().find(|run| run.id == run_id))
                else {
                    return Ok(None);
                };
                if PLANNABLE.contains(&run.status) {
                    apply_plan(run, &plan);
                }
                Ok(Some(run.clone()))
            }
            Self::DynamoDb(store) => store.finish_plan(repository_id, run_id, &plan).await,
        }
    }

    /// Applies `change` only if the run's status is in `from`, atomically:
    /// two callers can't both move a run out of the same state.
    pub async fn transition(
        &self,
        repository_id: u64,
        run_id: &str,
        from: &'static [RunState],
        change: &(dyn Fn(&mut StoredRun) + Send + Sync),
    ) -> Result<Transition, StoreError> {
        // Every change is audited in the same write (audit.rs).
        let audited = |run: &mut StoredRun| {
            let before = run.clone();
            change(run);
            crate::audit::record(&before, run, now());
        };
        let change: &(dyn Fn(&mut StoredRun) + Send + Sync) = &audited;
        match self {
            Self::Memory(store) => {
                let mut runs = store.runs.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(run) = runs
                    .get_mut(&repository_id)
                    .and_then(|list| list.iter_mut().find(|run| run.id == run_id))
                else {
                    return Ok(Transition::Missing);
                };
                if !from.contains(&run.status) {
                    return Ok(Transition::Unchanged(run.clone()));
                }
                change(run);
                run.version += 1;
                Ok(Transition::Changed(run.clone()))
            }
            Self::DynamoDb(store) => store.transition(repository_id, run_id, from, change).await,
        }
    }

    /// Records an event that changes nothing else, such as a refused request.
    pub async fn append_event(
        &self,
        repository_id: u64,
        run_id: &str,
        event: crate::audit::RunEvent,
    ) -> Result<(), StoreError> {
        self.transition(repository_id, run_id, ALL_STATES, &|run| {
            crate::audit::append(run, vec![event.clone()]);
        })
        .await
        .map(|_| ())
    }

    pub async fn run(
        &self,
        repository_id: u64,
        run_id: &str,
    ) -> Result<Option<StoredRun>, StoreError> {
        match self {
            Self::Memory(store) => Ok(store
                .runs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&repository_id)
                .and_then(|runs| runs.iter().find(|run| run.id == run_id).cloned())),
            Self::DynamoDb(store) => store.run(repository_id, run_id).await,
        }
    }

    pub async fn last_event(
        &self,
        repository_id: u64,
    ) -> Result<Option<ReceivedEvent>, StoreError> {
        match self {
            Self::Memory(store) => Ok(store
                .events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&repository_id)
                .cloned()),
            Self::DynamoDb(store) => store.last_event(repository_id).await,
        }
    }
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is after 1970")
        .as_millis()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is after 1970")
        .as_secs()
}

#[derive(Debug, Default)]
pub struct MemoryStore {
    /// Repository id → its versions, oldest first. The `Mutex` lets many
    /// requests share the map safely; each holds the lock only briefly.
    versions: Mutex<HashMap<u64, Vec<StoredPolicy>>>,
    targets: Mutex<HashMap<u64, StoredTarget>>,
    deliveries: Mutex<std::collections::HashSet<String>>,
    /// (repository, pull request) → current head commit and its run.
    heads: Mutex<HashMap<(u64, u64), (String, String)>>,
    /// Repository id → runs, oldest first.
    runs: Mutex<HashMap<u64, Vec<StoredRun>>>,
    events: Mutex<HashMap<u64, ReceivedEvent>>,
    slots: Mutex<HashMap<u64, Slots>>,
    /// (repository, run id) → its check on the pull request.
    checks: Mutex<HashMap<(u64, String), PostedCheck>>,
}

impl MemoryStore {
    fn record_pull_request(&self, event: PullRequestEvent) -> ReceivedEvent {
        let mut heads = self.heads.lock().unwrap_or_else(PoisonError::into_inner);
        let mut runs = self.runs.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (event.repository_id, event.number);
        let previous = heads.get(&key).cloned();
        let received_at = now();
        let (run_id, superseded, new_run) = match previous {
            Some((sha, run_id)) if sha == event.head_sha && !event.rerun => (run_id, None, false),
            previous => {
                let run = StoredRun::start(&event, received_at);
                let list = runs.entry(event.repository_id).or_default();
                if let Some((_, old_id)) = &previous
                    && let Some(old) = list.iter_mut().find(|r| r.id == *old_id)
                {
                    let before = old.clone();
                    old.status = RunState::Superseded;
                    old.superseded_by = Some(run.id.clone());
                    crate::audit::record(&before, old, received_at);
                }
                heads.insert(key, (event.head_sha.clone(), run.id.clone()));
                list.push(run.clone());
                (run.id, previous.map(|(sha, _)| sha), true)
            }
        };
        let received = ReceivedEvent {
            event,
            received_at,
            superseded,
            run_id,
            new_run,
        };
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(received.event.repository_id, received.clone());
        received
    }

    fn targets(&self) -> std::sync::MutexGuard<'_, HashMap<u64, StoredTarget>> {
        self.targets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn list(&self, repository_id: u64) -> Vec<StoredPolicy> {
        let versions = self.versions.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = versions.get(&repository_id).cloned().unwrap_or_default();
        list.reverse();
        list
    }

    fn create(
        &self,
        repository_id: u64,
        expected_current: Option<u32>,
        next: impl FnOnce(Option<u32>) -> StoredPolicy,
    ) -> Result<StoredPolicy, StoreError> {
        let mut versions = self.versions.lock().unwrap_or_else(PoisonError::into_inner);
        let list = versions.entry(repository_id).or_default();
        let current = list.last().map(|stored| stored.version);
        if current != expected_current {
            return Err(StoreError::Conflict { current });
        }
        let stored = next(current);
        list.push(stored.clone());
        Ok(stored)
    }
}

/// Versions in the shared app-state table (`pk`/`sk` strings, see
/// infra/terraform/main.tf). One item per version:
///
/// | pk       | sk                  | version | created_by | created_at | policy (JSON) |
/// |----------|---------------------|---------|------------|------------|---------------|
/// | `REPO#7` | `POLICY#0000000002` | 2       | octo       | 1765...    | {...}         |
///
/// The version is zero-padded so the sort key orders like the number: a query
/// read backwards returns the newest version first.
pub struct DynamoStore {
    client: Client,
    table: String,
    /// Local development (AWS Emulator): a missing table is recreated, because
    /// the emulator loses everything when it restarts. Never on AWS.
    local: bool,
}

const POLICY_PREFIX: &str = "POLICY#";

fn partition_key(repository_id: u64) -> AttributeValue {
    AttributeValue::S(format!("REPO#{repository_id}"))
}

/// True for an `http(s)://` URL whose host is this machine.
pub(crate) fn is_loopback(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or_default();
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    matches!(host, "127.0.0.1" | "localhost") || rest.starts_with("[::1]")
}

fn sort_key(version: u32) -> AttributeValue {
    AttributeValue::S(format!("{POLICY_PREFIX}{version:010}"))
}

impl DynamoStore {
    pub fn new(client: Client, table: String) -> Self {
        Self {
            client,
            table,
            local: false,
        }
    }

    /// A store that recreates its table when it disappears; local only.
    pub fn local(client: Client, table: String) -> Self {
        Self {
            local: true,
            ..Self::new(client, table)
        }
    }

    /// After a failure: if this is a local store whose table is gone, create
    /// it again and say so, so the caller can retry once.
    async fn recreated_table(&self) -> bool {
        self.local && matches!(self.ensure_table().await, Ok(true))
    }

    /// Local development only: creates the table, with the same keys as
    /// infra/terraform/main.tf, if it does not exist yet.
    /// Returns whether it had to create the table.
    async fn ensure_table(&self) -> Result<bool, ()> {
        use aws_sdk_dynamodb::types::{
            AttributeDefinition, BillingMode, KeySchemaElement, KeyType, ScalarAttributeType,
        };
        // A table being deleted still answers for a moment; wait it out (5 s at
        // most) so it can be created again.
        for _ in 0..20 {
            let described = self
                .client
                .describe_table()
                .table_name(&self.table)
                .send()
                .await;
            match described {
                Ok(output)
                    if output.table().and_then(|t| t.table_status())
                        == Some(&aws_sdk_dynamodb::types::TableStatus::Deleting) =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                Ok(_) => return Ok(false),
                Err(err)
                    if err
                        .as_service_error()
                        .is_some_and(|e| e.is_resource_not_found_exception()) =>
                {
                    break;
                }
                Err(err) => {
                    unavailable("reach the table", &err);
                    return Err(());
                }
            }
        }
        let attribute = |name: &str| {
            AttributeDefinition::builder()
                .attribute_name(name)
                .attribute_type(ScalarAttributeType::S)
                .build()
                .expect("name and type are set")
        };
        let key = |name: &str, kind| {
            KeySchemaElement::builder()
                .attribute_name(name)
                .key_type(kind)
                .build()
                .expect("name and type are set")
        };
        self.client
            .create_table()
            .table_name(&self.table)
            .billing_mode(BillingMode::PayPerRequest)
            .attribute_definitions(attribute("pk"))
            .attribute_definitions(attribute("sk"))
            .key_schema(key("pk", KeyType::Hash))
            .key_schema(key("sk", KeyType::Range))
            .send()
            .await
            .map_err(|err| {
                unavailable("create the table", &err);
            })?;
        // Queries fail with "not found" until the new table is active.
        for _ in 0..40 {
            let status = self
                .client
                .describe_table()
                .table_name(&self.table)
                .send()
                .await
                .ok()
                .and_then(|output| output.table().and_then(|t| t.table_status().cloned()));
            if status == Some(aws_sdk_dynamodb::types::TableStatus::Active) {
                println!("policy versions: created table {}", self.table);
                return Ok(true);
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        eprintln!(
            "DynamoDB: table {} was created but never became active",
            self.table
        );
        Err(())
    }

    async fn list(&self, repository_id: u64) -> Result<Vec<StoredPolicy>, StoreError> {
        match self.list_once(repository_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.list_once(repository_id).await
            }
            result => result,
        }
    }

    async fn list_once(&self, repository_id: u64) -> Result<Vec<StoredPolicy>, StoreError> {
        // The paginator follows `LastEvaluatedKey` until every page is read.
        let items: Vec<_> = self
            .versions_query(repository_id)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<_, _>>()
            .await
            .map_err(|err| unavailable("list policy versions", &err))?;
        items.iter().map(from_item).collect()
    }

    /// The newest version, or `None` before the first save.
    async fn current(&self, repository_id: u64) -> Result<Option<u32>, StoreError> {
        let output = self
            .versions_query(repository_id)
            .limit(1)
            .send()
            .await
            .map_err(|err| unavailable("read the current policy version", &err))?;
        match output.items().first() {
            Some(item) => Ok(Some(from_item(item)?.version)),
            None => Ok(None),
        }
    }

    /// A repository's versions, newest first.
    fn versions_query(
        &self,
        repository_id: u64,
    ) -> aws_sdk_dynamodb::operation::query::builders::QueryFluentBuilder {
        self.client
            .query()
            .table_name(&self.table)
            .key_condition_expression("pk = :pk AND begins_with(sk, :prefix)")
            .expression_attribute_values(":pk", partition_key(repository_id))
            .expression_attribute_values(":prefix", AttributeValue::S(POLICY_PREFIX.into()))
            .scan_index_forward(false)
    }

    async fn create(
        &self,
        repository_id: u64,
        expected_current: Option<u32>,
        next: impl Fn(Option<u32>) -> StoredPolicy,
    ) -> Result<StoredPolicy, StoreError> {
        match self
            .create_once(repository_id, expected_current, &next)
            .await
        {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.create_once(repository_id, expected_current, &next)
                    .await
            }
            result => result,
        }
    }

    async fn create_once(
        &self,
        repository_id: u64,
        expected_current: Option<u32>,
        next: &impl Fn(Option<u32>) -> StoredPolicy,
    ) -> Result<StoredPolicy, StoreError> {
        let current = self.current(repository_id).await?;
        if current != expected_current {
            return Err(StoreError::Conflict { current });
        }
        let stored = next(current);
        let policy = serde_json::to_string(&stored.policy).map_err(|err| {
            eprintln!("could not encode a policy: {err}");
            StoreError::Unavailable
        })?;

        // Two editors can both read version 1 and both try to write version 2.
        // The condition lets exactly one of them create that item; the other
        // gets a conflict, as in the memory store.
        let result = self
            .client
            .put_item()
            .table_name(&self.table)
            .item("pk", partition_key(repository_id))
            .item("sk", sort_key(stored.version))
            .item("entity", AttributeValue::S("policy_version".into()))
            .item("version", AttributeValue::N(stored.version.to_string()))
            .item("created_by", AttributeValue::S(stored.created_by.clone()))
            .item(
                "created_at",
                AttributeValue::N(stored.created_at.to_string()),
            )
            .item("policy", AttributeValue::S(policy))
            .condition_expression("attribute_not_exists(pk)")
            .send()
            .await;
        match result {
            Ok(_) => Ok(stored),
            Err(err)
                if err
                    .as_service_error()
                    .is_some_and(|e| e.is_conditional_check_failed_exception()) =>
            {
                Err(StoreError::Conflict {
                    current: self.current(repository_id).await?,
                })
            }
            Err(err) => Err(unavailable("save a policy version", &err)),
        }
    }
}

/// The runs holding a repository's concurrency slots (FR-17; see
/// limits.rs). `version` makes every change a compare-and-swap.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slots {
    pub held: Vec<Slot>,
    #[serde(skip)]
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub run_id: String,
    /// Seconds since 1970, when the run took the slot.
    pub at: u64,
}

impl Store {
    pub async fn slots(&self, repository_id: u64) -> Result<Slots, StoreError> {
        match self {
            Self::Memory(store) => Ok(store
                .slots
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&repository_id)
                .cloned()
                .unwrap_or_default()),
            Self::DynamoDb(store) => store.slots(repository_id).await,
        }
    }

    /// Saves `slots` only if nobody saved since they were read (their
    /// `version`). False when someone did: read again and decide again.
    pub async fn save_slots(&self, repository_id: u64, slots: &Slots) -> Result<bool, StoreError> {
        match self {
            Self::Memory(store) => {
                let mut all = store.slots.lock().unwrap_or_else(PoisonError::into_inner);
                let current = all.entry(repository_id).or_default();
                if current.version != slots.version {
                    return Ok(false);
                }
                *current = Slots {
                    held: slots.held.clone(),
                    version: slots.version + 1,
                };
                Ok(true)
            }
            Self::DynamoDb(store) => store.save_slots(repository_id, slots).await,
        }
    }
}

const SLOTS_KEY: &str = "SLOTS";

impl DynamoStore {
    async fn slots(&self, repository_id: u64) -> Result<Slots, StoreError> {
        match self.slots_once(repository_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.slots_once(repository_id).await
            }
            result => result,
        }
    }

    async fn slots_once(&self, repository_id: u64) -> Result<Slots, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", partition_key(repository_id))
            .key("sk", AttributeValue::S(SLOTS_KEY.into()))
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("read the concurrency slots", &err))?;
        let Some(item) = output.item() else {
            return Ok(Slots::default());
        };
        let parsed = (|| {
            let held = serde_json::from_str(item.get("held")?.as_s().ok()?).ok()?;
            let version = item.get("slots_version")?.as_n().ok()?.parse().ok()?;
            Some(Slots { held, version })
        })();
        parsed.ok_or_else(|| {
            eprintln!("DynamoDB: unreadable concurrency slots for repository {repository_id}");
            StoreError::Unavailable
        })
    }

    async fn save_slots(&self, repository_id: u64, slots: &Slots) -> Result<bool, StoreError> {
        let held = serde_json::to_string(&slots.held).map_err(|_| StoreError::Unavailable)?;
        let condition = if slots.version == 0 {
            "attribute_not_exists(pk) OR slots_version = :v"
        } else {
            "slots_version = :v"
        };
        let saved = self
            .client
            .put_item()
            .table_name(&self.table)
            .item("pk", partition_key(repository_id))
            .item("sk", AttributeValue::S(SLOTS_KEY.into()))
            .item("entity", AttributeValue::S("slots".into()))
            .item("held", AttributeValue::S(held))
            .item(
                "slots_version",
                AttributeValue::N((slots.version + 1).to_string()),
            )
            .condition_expression(condition)
            .expression_attribute_values(":v", AttributeValue::N(slots.version.to_string()))
            .send()
            .await;
        match saved {
            Ok(_) => Ok(true),
            Err(err)
                if err
                    .as_service_error()
                    .is_some_and(|e| e.is_conditional_check_failed_exception()) =>
            {
                Ok(false)
            }
            Err(err) => Err(unavailable("save the concurrency slots", &err)),
        }
    }
}

/// A run's check on its pull request (pr_check.rs): `sk` is `CHECK#<run id>`.
/// Reports for one pull request never overlap, so a plain write is enough.
impl Store {
    pub async fn posted_check(
        &self,
        repository_id: u64,
        run_id: &str,
    ) -> Result<Option<PostedCheck>, StoreError> {
        match self {
            Self::Memory(store) => Ok(store
                .checks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&(repository_id, run_id.to_owned()))
                .cloned()),
            Self::DynamoDb(store) => store.posted_check(repository_id, run_id).await,
        }
    }

    pub async fn save_posted_check(
        &self,
        repository_id: u64,
        run_id: &str,
        check: &PostedCheck,
    ) -> Result<(), StoreError> {
        match self {
            Self::Memory(store) => {
                store
                    .checks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert((repository_id, run_id.to_owned()), check.clone());
                Ok(())
            }
            Self::DynamoDb(store) => store.save_posted_check(repository_id, run_id, check).await,
        }
    }
}

impl DynamoStore {
    async fn posted_check(
        &self,
        repository_id: u64,
        run_id: &str,
    ) -> Result<Option<PostedCheck>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", partition_key(repository_id))
            .key("sk", AttributeValue::S(format!("CHECK#{run_id}")))
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("read a pull request check", &err))?;
        let Some(item) = output.item() else {
            return Ok(None);
        };
        item.get("posted")
            .and_then(|v| v.as_s().ok())
            .and_then(|json| serde_json::from_str(json).ok())
            .map(Some)
            .ok_or_else(|| {
                eprintln!("DynamoDB: unreadable pull request check for run {run_id}");
                StoreError::Unavailable
            })
    }

    async fn save_posted_check(
        &self,
        repository_id: u64,
        run_id: &str,
        check: &PostedCheck,
    ) -> Result<(), StoreError> {
        let posted = serde_json::to_string(check).map_err(|_| StoreError::Unavailable)?;
        self.client
            .put_item()
            .table_name(&self.table)
            .item("pk", partition_key(repository_id))
            .item("sk", AttributeValue::S(format!("CHECK#{run_id}")))
            .item("entity", AttributeValue::S("pull_request_check".into()))
            .item("posted", AttributeValue::S(posted))
            .send()
            .await
            .map(|_| ())
            .map_err(|err| unavailable("save a pull request check", &err))
    }
}

const PREVIEW_TARGET_KEY: &str = "PREVIEW_TARGET";

impl DynamoStore {
    async fn preview_target(&self, repository_id: u64) -> Result<Option<StoredTarget>, StoreError> {
        match self.preview_target_once(repository_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.preview_target_once(repository_id).await
            }
            result => result,
        }
    }

    async fn preview_target_once(
        &self,
        repository_id: u64,
    ) -> Result<Option<StoredTarget>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", partition_key(repository_id))
            .key("sk", AttributeValue::S(PREVIEW_TARGET_KEY.into()))
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("read the preview target", &err))?;
        let Some(item) = output.item() else {
            return Ok(None);
        };
        let text = |name: &str| item.get(name).and_then(|value| value.as_s().ok());
        let parsed = (|| {
            Some(StoredTarget {
                target: serde_json::from_str(text("target")?).ok()?,
                updated_by: text("updated_by")?.clone(),
                updated_at: item.get("updated_at")?.as_n().ok()?.parse().ok()?,
            })
        })();
        match parsed {
            Some(stored) => Ok(Some(stored)),
            None => {
                eprintln!("DynamoDB: unreadable preview target for repository {repository_id}");
                Err(StoreError::Unavailable)
            }
        }
    }

    async fn save_preview_target(
        &self,
        repository_id: u64,
        stored: StoredTarget,
    ) -> Result<StoredTarget, StoreError> {
        match self.save_preview_target_once(repository_id, &stored).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.save_preview_target_once(repository_id, &stored)
                    .await?
            }
            result => result?,
        }
        Ok(stored)
    }

    async fn save_preview_target_once(
        &self,
        repository_id: u64,
        stored: &StoredTarget,
    ) -> Result<(), StoreError> {
        let target = serde_json::to_string(&stored.target).map_err(|err| {
            eprintln!("could not encode a preview target: {err}");
            StoreError::Unavailable
        })?;
        self.client
            .put_item()
            .table_name(&self.table)
            .item("pk", partition_key(repository_id))
            .item("sk", AttributeValue::S(PREVIEW_TARGET_KEY.into()))
            .item("entity", AttributeValue::S("preview_target".into()))
            .item("target", AttributeValue::S(target))
            .item("updated_by", AttributeValue::S(stored.updated_by.clone()))
            .item(
                "updated_at",
                AttributeValue::N(stored.updated_at.to_string()),
            )
            .send()
            .await
            .map_err(|err| unavailable("save the preview target", &err))?;
        Ok(())
    }
}

const LAST_EVENT_KEY: &str = "LAST_EVENT";

/// Webhook items: `DELIVERY#<id>`/`RECEIPT` (expires through the table's
/// `expires_at` TTL), `REPO#<id>`/`PR#<n>` with the head commit, and
/// `REPO#<id>`/`LAST_EVENT` with the newest event as JSON.
impl DynamoStore {
    async fn record_delivery(&self, delivery_id: &str) -> Result<bool, StoreError> {
        match self.record_delivery_once(delivery_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.record_delivery_once(delivery_id).await
            }
            result => result,
        }
    }

    async fn record_delivery_once(&self, delivery_id: &str) -> Result<bool, StoreError> {
        let result = self
            .client
            .put_item()
            .table_name(&self.table)
            .item("pk", AttributeValue::S(format!("DELIVERY#{delivery_id}")))
            .item("sk", AttributeValue::S("RECEIPT".into()))
            .item("entity", AttributeValue::S("webhook_receipt".into()))
            .item("received_at", AttributeValue::N(now().to_string()))
            .item(
                "expires_at",
                AttributeValue::N((now() + DELIVERY_TTL_SECONDS).to_string()),
            )
            .condition_expression("attribute_not_exists(pk)")
            .send()
            .await;
        match result {
            Ok(_) => Ok(true),
            Err(err)
                if err
                    .as_service_error()
                    .is_some_and(|e| e.is_conditional_check_failed_exception()) =>
            {
                Ok(false)
            }
            Err(err) => Err(unavailable("record a webhook delivery", &err)),
        }
    }

    async fn record_pull_request(
        &self,
        event: PullRequestEvent,
    ) -> Result<ReceivedEvent, StoreError> {
        match self.record_pull_request_once(&event).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.record_pull_request_once(&event).await
            }
            result => result,
        }
    }

    async fn record_pull_request_once(
        &self,
        event: &PullRequestEvent,
    ) -> Result<ReceivedEvent, StoreError> {
        let head_key = AttributeValue::S(format!("PR#{:010}", event.number));
        let head = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", partition_key(event.repository_id))
            .key("sk", head_key.clone())
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("read a pull request head", &err))?;
        let text = |name: &str| {
            head.item()
                .and_then(|item| item.get(name))
                .and_then(|value| value.as_s().ok())
                .cloned()
        };
        let (previous_sha, previous_run) = (text("head_sha"), text("run_id"));
        let received_at = now();

        let (run_id, superseded, new_run) = match (&previous_sha, &previous_run) {
            (Some(sha), Some(run_id)) if *sha == event.head_sha && !event.rerun => {
                (run_id.clone(), None, false)
            }
            _ => {
                let run = StoredRun::start(event, received_at);
                self.put_run(&run, true).await?;
                self.client
                    .put_item()
                    .table_name(&self.table)
                    .item("pk", partition_key(event.repository_id))
                    .item("sk", head_key)
                    .item("entity", AttributeValue::S("pull_request_head".into()))
                    .item("head_sha", AttributeValue::S(event.head_sha.clone()))
                    .item("run_id", AttributeValue::S(run.id.clone()))
                    .send()
                    .await
                    .map_err(|err| unavailable("record a pull request head", &err))?;
                if let Some(old_id) = &previous_run
                    && let Some(mut old) = self.run_once(event.repository_id, old_id).await?
                {
                    let before = old.clone();
                    old.status = RunState::Superseded;
                    old.superseded_by = Some(run.id.clone());
                    crate::audit::record(&before, &mut old, received_at);
                    self.put_run(&old, false).await?;
                }
                (run.id, previous_sha, true)
            }
        };

        let received = ReceivedEvent {
            event: event.clone(),
            received_at,
            superseded,
            run_id,
            new_run,
        };
        let json = serde_json::to_string(&received.event).map_err(|_| StoreError::Unavailable)?;
        let mut put = self
            .client
            .put_item()
            .table_name(&self.table)
            .item("pk", partition_key(event.repository_id))
            .item("sk", AttributeValue::S(LAST_EVENT_KEY.into()))
            .item("entity", AttributeValue::S("last_event".into()))
            .item("event", AttributeValue::S(json))
            .item("run_id", AttributeValue::S(received.run_id.clone()))
            .item(
                "received_at",
                AttributeValue::N(received.received_at.to_string()),
            );
        if let Some(sha) = &received.superseded {
            put = put.item("superseded", AttributeValue::S(sha.clone()));
        }
        put.send()
            .await
            .map_err(|err| unavailable("record the last event", &err))?;
        Ok(received)
    }

    /// Writes a run as JSON under `RUN#<id>`, with its status alongside so
    /// writes can be conditional. `new` refuses to overwrite one.
    async fn put_run(&self, run: &StoredRun, new: bool) -> Result<(), StoreError> {
        self.put_run_if(run, if new { Expect::New } else { Expect::Any })
            .await
            .map(|_| ())
    }

    /// `Ok(false)` when the stored run didn't match `expect`.
    async fn put_run_if(&self, run: &StoredRun, expect: Expect) -> Result<bool, StoreError> {
        let json = serde_json::to_string(run).map_err(|_| StoreError::Unavailable)?;
        let mut put = self
            .client
            .put_item()
            .table_name(&self.table)
            .item("pk", partition_key(run.repository_id))
            .item("sk", AttributeValue::S(format!("RUN#{}", run.id)))
            .item("entity", AttributeValue::S("run".into()))
            .item("run", AttributeValue::S(json))
            .item(
                "run_status",
                AttributeValue::S(status_name(run.status).into()),
            )
            .item("run_version", AttributeValue::N(run.version.to_string()));
        let statuses = match expect {
            Expect::Status(statuses) | Expect::Version(statuses, _) => statuses,
            Expect::New | Expect::Any => &[],
        };
        let mut expression = Vec::new();
        for (i, status) in statuses.iter().enumerate() {
            expression.push(format!("run_status = :s{i}"));
            put = put.expression_attribute_values(
                format!(":s{i}"),
                AttributeValue::S(status_name(*status).into()),
            );
        }
        let statuses = format!("({})", expression.join(" OR "));
        let condition = match expect {
            Expect::New => Some("attribute_not_exists(pk)".to_string()),
            Expect::Status(_) => Some(statuses),
            Expect::Version(_, version) => {
                // Runs saved before versions existed have no attribute: version 0.
                let version_check = if version == 0 {
                    "(attribute_not_exists(run_version) OR run_version = :v)"
                } else {
                    "run_version = :v"
                };
                put = put.expression_attribute_values(":v", AttributeValue::N(version.to_string()));
                Some(format!("{statuses} AND {version_check}"))
            }
            Expect::Any => None,
        };
        if let Some(condition) = condition {
            put = put.condition_expression(condition);
        }
        match put.send().await {
            Ok(_) => Ok(true),
            Err(err)
                if err
                    .as_service_error()
                    .is_some_and(|e| e.is_conditional_check_failed_exception()) =>
            {
                Ok(false)
            }
            Err(err) => Err(unavailable("save a run", &err)),
        }
    }

    async fn finish_analysis(
        &self,
        repository_id: u64,
        run_id: &str,
        outcome: &Result<ChangeAnalysis, String>,
    ) -> Result<Option<StoredRun>, StoreError> {
        let Some(mut run) = self.run(repository_id, run_id).await? else {
            return Ok(None);
        };
        if !ANALYZABLE.contains(&run.status) {
            return Ok(Some(run));
        }
        apply_analysis(&mut run, outcome);
        if self.put_run_if(&run, Expect::Status(ANALYZABLE)).await? {
            Ok(Some(run))
        } else {
            // Superseded meanwhile: keep what is stored.
            self.run(repository_id, run_id).await
        }
    }

    async fn transition(
        &self,
        repository_id: u64,
        run_id: &str,
        from: &'static [RunState],
        change: &(dyn Fn(&mut StoredRun) + Send + Sync),
    ) -> Result<Transition, StoreError> {
        // Someone else saving between the read and the write means reading
        // again and reapplying the change, a few times at most.
        for _ in 0..5 {
            let Some(mut run) = self.run(repository_id, run_id).await? else {
                return Ok(Transition::Missing);
            };
            if !from.contains(&run.status) {
                return Ok(Transition::Unchanged(run));
            }
            let read_at = run.version;
            change(&mut run);
            run.version = read_at + 1;
            if self
                .put_run_if(&run, Expect::Version(from, read_at))
                .await?
            {
                return Ok(Transition::Changed(run));
            }
        }
        Ok(match self.run(repository_id, run_id).await? {
            Some(run) => Transition::Unchanged(run),
            None => Transition::Missing,
        })
    }

    async fn finish_plan(
        &self,
        repository_id: u64,
        run_id: &str,
        plan: &CompiledPlan,
    ) -> Result<Option<StoredRun>, StoreError> {
        let Some(mut run) = self.run(repository_id, run_id).await? else {
            return Ok(None);
        };
        if !PLANNABLE.contains(&run.status) {
            return Ok(Some(run));
        }
        apply_plan(&mut run, plan);
        if self.put_run_if(&run, Expect::Status(PLANNABLE)).await? {
            Ok(Some(run))
        } else {
            self.run(repository_id, run_id).await
        }
    }

    async fn runs(&self, repository_id: u64) -> Result<Vec<StoredRun>, StoreError> {
        match self.runs_once(repository_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.runs_once(repository_id).await
            }
            result => result,
        }
    }

    async fn runs_once(&self, repository_id: u64) -> Result<Vec<StoredRun>, StoreError> {
        let output = self
            .client
            .query()
            .table_name(&self.table)
            .key_condition_expression("pk = :pk AND begins_with(sk, :prefix)")
            .expression_attribute_values(":pk", partition_key(repository_id))
            .expression_attribute_values(":prefix", AttributeValue::S("RUN#".into()))
            .scan_index_forward(false)
            .limit(RUN_PAGE as i32)
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("list runs", &err))?;
        output.items().iter().map(run_from_item).collect()
    }

    async fn run(&self, repository_id: u64, run_id: &str) -> Result<Option<StoredRun>, StoreError> {
        match self.run_once(repository_id, run_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.run_once(repository_id, run_id).await
            }
            result => result,
        }
    }

    async fn run_once(
        &self,
        repository_id: u64,
        run_id: &str,
    ) -> Result<Option<StoredRun>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", partition_key(repository_id))
            .key("sk", AttributeValue::S(format!("RUN#{run_id}")))
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("read a run", &err))?;
        output.item().map(run_from_item).transpose()
    }

    async fn last_event(&self, repository_id: u64) -> Result<Option<ReceivedEvent>, StoreError> {
        match self.last_event_once(repository_id).await {
            Err(StoreError::Unavailable) if self.recreated_table().await => {
                self.last_event_once(repository_id).await
            }
            result => result,
        }
    }

    async fn last_event_once(
        &self,
        repository_id: u64,
    ) -> Result<Option<ReceivedEvent>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", partition_key(repository_id))
            .key("sk", AttributeValue::S(LAST_EVENT_KEY.into()))
            .consistent_read(true)
            .send()
            .await
            .map_err(|err| unavailable("read the last event", &err))?;
        let Some(item) = output.item() else {
            return Ok(None);
        };
        let text = |name: &str| item.get(name).and_then(|value| value.as_s().ok());
        let parsed = (|| {
            Some(ReceivedEvent {
                event: serde_json::from_str(text("event")?).ok()?,
                received_at: item.get("received_at")?.as_n().ok()?.parse().ok()?,
                superseded: text("superseded").cloned(),
                run_id: text("run_id")?.clone(),
                new_run: false,
            })
        })();
        parsed.map(Some).ok_or_else(|| {
            eprintln!("DynamoDB: unreadable last event for repository {repository_id}");
            StoreError::Unavailable
        })
    }
}

/// What `Store::transition` did.
#[derive(Debug)]
pub enum Transition {
    Changed(StoredRun),
    /// The run wasn't in an allowed state (or another caller moved it first).
    Unchanged(StoredRun),
    Missing,
}

/// Every status, for a change allowed whatever the run's state.
const ALL_STATES: &[RunState] = &[
    RunState::Queued,
    RunState::Analyzed,
    RunState::AnalysisFailed,
    RunState::Planned,
    RunState::Dispatching,
    RunState::Executing,
    RunState::DispatchFailed,
    RunState::ChecksPassed,
    RunState::ChecksFailed,
    RunState::AwaitingApproval,
    RunState::Blocked,
    RunState::ReleaseReady,
    RunState::Rejected,
    RunState::LimitReached,
    RunState::Superseded,
];

/// A plan replaces only an analyzed run's wait: never a superseded run.
const PLANNABLE: &[RunState] = &[RunState::Analyzed];

enum Expect {
    New,
    Status(&'static [RunState]),
    /// One of these statuses, and still at this version.
    Version(&'static [RunState], u64),
    Any,
}

/// Statuses an analysis may replace: a superseded run stays superseded.
const ANALYZABLE: &[RunState] = &[RunState::Queued, RunState::AnalysisFailed];

fn status_name(status: RunState) -> &'static str {
    match status {
        RunState::Queued => "queued",
        RunState::Analyzed => "analyzed",
        RunState::AnalysisFailed => "analysis_failed",
        RunState::Superseded => "superseded",
        RunState::Planned => "planned",
        RunState::Dispatching => "dispatching",
        RunState::Executing => "executing",
        RunState::DispatchFailed => "dispatch_failed",
        RunState::ChecksPassed => "checks_passed",
        RunState::ChecksFailed => "checks_failed",
        RunState::AwaitingApproval => "awaiting_approval",
        RunState::Blocked => "blocked",
        RunState::ReleaseReady => "release_ready",
        RunState::Rejected => "rejected",
        RunState::LimitReached => "limit_reached",
    }
}

fn apply_plan(run: &mut StoredRun, plan: &CompiledPlan) {
    let before = run.clone();
    run.status = RunState::Planned;
    run.plan = Some(plan.clone());
    crate::audit::record(&before, run, now());
}

fn apply_analysis(run: &mut StoredRun, outcome: &Result<ChangeAnalysis, String>) {
    let before = run.clone();
    apply(run, outcome);
    crate::audit::record(&before, run, now());
}

fn apply(run: &mut StoredRun, outcome: &Result<ChangeAnalysis, String>) {
    match outcome {
        Ok(analysis) => {
            run.status = RunState::Analyzed;
            run.analysis = Some(analysis.clone());
            run.analysis_error = None;
        }
        Err(message) => {
            run.status = RunState::AnalysisFailed;
            run.analysis_error = Some(message.clone());
        }
    }
}

fn run_from_item(item: &HashMap<String, AttributeValue>) -> Result<StoredRun, StoreError> {
    item.get("run")
        .and_then(|value| value.as_s().ok())
        .and_then(|json| serde_json::from_str(json).ok())
        .ok_or_else(|| {
            eprintln!(
                "DynamoDB: unreadable run item {:?}",
                item.get("sk").and_then(|v| v.as_s().ok())
            );
            StoreError::Unavailable
        })
}

fn unavailable(action: &str, err: &dyn std::error::Error) -> StoreError {
    // The top level plus its source is enough to tell "no credentials" from
    // "no such table".
    let source = err.source().map(|s| format!(": {s}")).unwrap_or_default();
    eprintln!("DynamoDB: could not {action}: {err}{source}");
    StoreError::Unavailable
}

/// Reads one item back into a `StoredPolicy`.
fn from_item(item: &HashMap<String, AttributeValue>) -> Result<StoredPolicy, StoreError> {
    let text = |name: &str| item.get(name).and_then(|value| value.as_s().ok());
    let number = |name: &str| item.get(name).and_then(|value| value.as_n().ok());
    let parsed = (|| {
        Some(StoredPolicy {
            version: number("version")?.parse().ok()?,
            created_by: text("created_by")?.clone(),
            created_at: number("created_at")?.parse().ok()?,
            policy: serde_json::from_str(text("policy")?).ok()?,
        })
    })();
    parsed.ok_or_else(|| {
        eprintln!(
            "DynamoDB: unreadable policy item {:?}",
            item.get("sk").and_then(|v| v.as_s().ok())
        );
        StoreError::Unavailable
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> ValidatedPolicy {
        PolicyDocument::starter().validate().policy.unwrap()
    }

    /// The rules both backends share.
    async fn numbers_versions_and_refuses_stale_saves(store: &Store, repo: u64) {
        // Webhook deliveries count once; a new head commit supersedes the old.
        let delivery = format!("test-{repo}");
        assert!(store.record_delivery(&delivery).await.unwrap());
        assert!(!store.record_delivery(&delivery).await.unwrap());
        assert!(store.last_event(repo).await.unwrap().is_none());
        let event = |sha: &str| crate::webhook::PullRequestEvent {
            repository_id: repo,
            repository: "octo/app".into(),
            number: 5,
            action: "synchronize".into(),
            title: "t".into(),
            head_sha: sha.into(),
            head_ref: "f".into(),
            sender: "octo".into(),
            installation_id: 1,
            default_branch: "main".into(),
            before_sha: None,
            rerun: false,
        };
        let first_head = store
            .record_pull_request(event(&"a".repeat(40)))
            .await
            .unwrap();
        assert_eq!(first_head.superseded, None);
        let second_head = store
            .record_pull_request(event(&"b".repeat(40)))
            .await
            .unwrap();
        assert_eq!(second_head.superseded, Some("a".repeat(40)));
        // Same commit again keeps its run; the new commit's run superseded the old.
        let again = store
            .record_pull_request(event(&"b".repeat(40)))
            .await
            .unwrap();
        assert_eq!(
            (again.run_id.as_str(), again.superseded),
            (second_head.run_id.as_str(), None)
        );
        let runs = store.runs(repo).await.unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(
            (runs[0].id.as_str(), runs[0].status),
            (second_head.run_id.as_str(), RunState::Queued)
        );
        assert_eq!(runs[1].status, RunState::Superseded);
        assert_eq!(
            runs[1].superseded_by.as_deref(),
            Some(second_head.run_id.as_str())
        );
        assert_eq!(
            store
                .run(repo, &first_head.run_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            RunState::Superseded
        );
        assert!(is_run_id(&first_head.run_id));
        assert!(!is_run_id("../RUN#x") && !is_run_id("0000000000000-ABCDEF0"));
        // An analysis lands on the current run, never on a superseded one.
        let analysis = stackspan_core::change_analysis::analyze(&[], 0);
        let done = store
            .finish_analysis(repo, &second_head.run_id, Ok(analysis.clone()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (done.status, done.analysis.as_ref()),
            (RunState::Analyzed, Some(&analysis))
        );
        assert_eq!(
            store
                .run(repo, &second_head.run_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            RunState::Analyzed
        );
        let old = store
            .finish_analysis(repo, &first_head.run_id, Err("late".into()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (old.status, old.analysis_error),
            (RunState::Superseded, None)
        );
        assert!(
            store
                .finish_analysis(repo, "0000000000000-abcdef0", Err("x".into()))
                .await
                .unwrap()
                .is_none()
        );
        let starter = stackspan_core::release_policy::PolicyDocument::starter();
        let plan = stackspan_core::plan::compile(
            &stackspan_core::plan::PlanContext {
                policy: &starter,
                policy_version: None,
                triggered: &[],
                revision: 1,
            },
            None,
            "policy",
        );
        let planned = store
            .finish_plan(repo, &second_head.run_id, plan.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (planned.status, planned.plan.as_ref()),
            (RunState::Planned, Some(&plan))
        );
        assert_eq!(
            store
                .run(repo, &second_head.run_id)
                .await
                .unwrap()
                .unwrap()
                .plan,
            Some(plan.clone())
        );
        let refused = store
            .finish_plan(repo, &first_head.run_id, plan)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((refused.status, refused.plan), (RunState::Superseded, None));
        // Concurrent transitions each land: a save that raced another one
        // reads again and reapplies its change instead of overwriting.
        let before = store.run(repo, &second_head.run_id).await.unwrap().unwrap();
        let mark = |marker: &'static str| {
            let id = second_head.run_id.clone();
            async move {
                store
                    .transition(repo, &id, &[RunState::Planned], &move |run| {
                        run.title.push_str(marker);
                    })
                    .await
                    .unwrap()
            }
        };
        tokio::join!(mark("+a"), mark("+b"), mark("+c"));
        let after = store.run(repo, &second_head.run_id).await.unwrap().unwrap();
        for marker in ["+a", "+b", "+c"] {
            assert!(
                after.title.contains(marker),
                "{marker} lost: {}",
                after.title
            );
        }
        assert_eq!(after.version, before.version + 3);
        // A status outside `from` refuses the change.
        assert!(matches!(
            store
                .transition(repo, &second_head.run_id, &[RunState::Executing], &|run| {
                    run.title.clear();
                })
                .await
                .unwrap(),
            Transition::Unchanged(_)
        ));

        let last = store.last_event(repo).await.unwrap().unwrap();
        assert_eq!(
            (last.event.head_sha, last.superseded, last.run_id),
            ("b".repeat(40), None, second_head.run_id)
        );

        let first = store
            .create(repo, None, policy(), "a".into())
            .await
            .unwrap();
        let second = store
            .create(repo, Some(1), policy(), "b".into())
            .await
            .unwrap();
        assert_eq!((first.version, second.version), (1, 2));

        let versions: Vec<u32> = store
            .list(repo)
            .await
            .unwrap()
            .iter()
            .map(|v| v.version)
            .collect();
        assert_eq!(versions, [2, 1], "newest first");

        let stale = store.create(repo, Some(1), policy(), "c".into()).await;
        assert_eq!(stale, Err(StoreError::Conflict { current: Some(2) }));
        let first_again = store.create(repo, None, policy(), "c".into()).await;
        assert_eq!(first_again, Err(StoreError::Conflict { current: Some(2) }));
        assert_eq!(store.list(repo).await.unwrap().len(), 2, "nothing written");

        // Another repository starts at 1.
        assert!(store.list(repo + 1).await.unwrap().is_empty());
        let other = store.create(repo + 1, None, policy(), "a".into()).await;
        assert_eq!(other.unwrap().version, 1);

        // The preview target: none, then saved, then replaced.
        assert_eq!(store.preview_target(repo).await.unwrap(), None);
        let target = |branch: &str| {
            let mut input =
                stackspan_core::preview_target::PreviewTargetInput::starter("us-east-1");
            input.amplify_app_id = "d1a2b3c4d5e6f7".into();
            input.branch = branch.into();
            input.role_arn = "arn:aws:iam::123456789012:role/stackspan-preview".into();
            input.validate("main").target.unwrap()
        };
        store
            .save_preview_target(repo, &target("preview-a"), "a".into())
            .await
            .unwrap();
        store
            .save_preview_target(repo, &target("preview-b"), "b".into())
            .await
            .unwrap();
        let current = store.preview_target(repo).await.unwrap().unwrap();
        assert_eq!(
            (current.target.branch.as_str(), current.updated_by.as_str()),
            ("preview-b", "b")
        );
        assert_eq!(store.preview_target(repo + 1).await.unwrap(), None);
        // A target and policy versions share the partition without mixing.
        assert_eq!(store.list(repo).await.unwrap().len(), 2);

        let saved = &store.list(repo).await.unwrap()[1];
        assert_eq!(saved.created_by, "a");
        assert_eq!(&saved.policy, policy().document());
    }

    #[test]
    fn only_this_machine_counts_as_local() {
        for url in [
            "https://127.0.0.1:9297",
            "http://localhost:8000",
            "http://[::1]:8000/",
        ] {
            assert!(is_loopback(url), "{url}");
        }
        for url in [
            "https://dynamodb.us-east-1.amazonaws.com",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "localhost:8000",
        ] {
            assert!(!is_loopback(url), "{url}");
        }
    }

    #[tokio::test]
    async fn memory_store() {
        numbers_versions_and_refuses_stale_saves(&Store::default(), 7).await;
    }

    /// Runs against AWS Emulator when `DYNAMODB_TEST=1`, through the same
    /// wrapper the API uses locally:
    ///
    /// ```sh
    /// ./scripts/with-local-aws.sh env DYNAMODB_TEST=1 cargo test -p stackspan-api dynamodb
    /// ```
    ///
    /// Skipped otherwise, so `cargo test` needs no Docker. It refuses to run
    /// against anything but this machine.
    #[tokio::test]
    async fn dynamodb_store() {
        if std::env::var("DYNAMODB_TEST").as_deref() != Ok("1") {
            eprintln!("skipped: run through scripts/with-local-aws.sh with DYNAMODB_TEST=1");
            return;
        }
        let endpoint = std::env::var("AWS_ENDPOINT_URL_DYNAMODB").unwrap_or_default();
        assert!(is_loopback(&endpoint), "not a local endpoint: {endpoint:?}");
        let config = aws_config::load_from_env().await;
        let client = Client::new(&config);
        let table = format!("stackspan-test-{}", now());
        let dynamo = DynamoStore::local(client.clone(), table.clone());
        dynamo.ensure_table().await.unwrap();
        dynamo.ensure_table().await.unwrap();
        let store = Store::DynamoDb(dynamo);
        numbers_versions_and_refuses_stale_saves(&store, 7).await;

        // Two saves racing from the same starting version: exactly one wins.
        let (a, b) = tokio::join!(
            store.create(9, None, policy(), "a".into()),
            store.create(9, None, policy(), "b".into()),
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(),
            1,
            "{a:?} {b:?}"
        );
        assert_eq!(store.list(9).await.unwrap().len(), 1);

        // The emulator restarted (the table is gone): the store recreates it.
        client
            .delete_table()
            .table_name(&table)
            .send()
            .await
            .unwrap();
        assert_eq!(store.list(9).await.unwrap(), vec![]);
        let fresh = store.create(9, None, policy(), "a".into()).await;
        assert_eq!(fresh.unwrap().version, 1);

        client
            .delete_table()
            .table_name(&table)
            .send()
            .await
            .unwrap();
    }
}
