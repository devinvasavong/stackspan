//! Saved policy versions (FR-04: immutable, numbered versions).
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
use intent_core::release_policy::{PolicyDocument, ValidatedPolicy};
use serde::Serialize;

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

#[derive(Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Someone else saved first. `current` is the newest version now.
    Conflict { current: Option<u32> },
    /// The database could not be reached or returned something unexpected.
    /// The details go to the log, not to the browser.
    Unavailable,
}

pub enum PolicyStore {
    Memory(MemoryStore),
    DynamoDb(DynamoStore),
}

impl Default for PolicyStore {
    fn default() -> Self {
        Self::Memory(MemoryStore::default())
    }
}

impl PolicyStore {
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
}

impl MemoryStore {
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
fn is_loopback(url: &str) -> bool {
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
    async fn numbers_versions_and_refuses_stale_saves(store: &PolicyStore, repo: u64) {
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
            "https://dynamodb.us-west-2.amazonaws.com",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "localhost:8000",
        ] {
            assert!(!is_loopback(url), "{url}");
        }
    }

    #[tokio::test]
    async fn memory_store() {
        numbers_versions_and_refuses_stale_saves(&PolicyStore::default(), 7).await;
    }

    /// Runs against AWS Emulator when `DYNAMODB_TEST=1`, through the same
    /// wrapper the API uses locally:
    ///
    /// ```sh
    /// ./scripts/with-local-aws.sh env DYNAMODB_TEST=1 cargo test -p intent-api dynamodb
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
        let table = format!("intent-test-{}", now());
        let dynamo = DynamoStore::local(client.clone(), table.clone());
        dynamo.ensure_table().await.unwrap();
        dynamo.ensure_table().await.unwrap();
        let store = PolicyStore::DynamoDb(dynamo);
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
