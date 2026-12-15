//! The evidence bucket (S3): each approval's release-ready manifest, kept
//! outside the database that the API itself writes (FR-14).
//!
//! An object is written once and never replaced:
//! - its key holds the manifest's SHA-256, and S3 checks the bytes against
//!   that checksum before storing them;
//! - the write is conditional on no object existing (`If-None-Match: *`), so
//!   a second write, even of the same key, can't overwrite it;
//! - the bucket is versioned (Terraform), so a deletion keeps the old version.
//!
//! The manifest in DynamoDB stays the source of truth for the dashboard. A
//! failed upload leaves the approval standing and is tried again on the
//! manifest's next download.

use aws_sdk_s3::Client;
use aws_sdk_s3::error::ProvideErrorMetadata;
use aws_sdk_s3::primitives::ByteStream;
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::store::is_loopback;

/// Where a manifest was stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestArchive {
    pub bucket: String,
    pub key: String,
    /// Seconds since 1970.
    pub at: u64,
}

pub struct EvidenceStore {
    client: Client,
    bucket: String,
}

impl EvidenceStore {
    /// `EVIDENCE_BUCKET` on Lambda. Locally, only with a loopback S3 endpoint
    /// (scripts/with-local-aws.sh), so a local API never writes to real AWS;
    /// the bucket is created there if it is missing.
    pub async fn from_env(on_lambda: bool) -> Option<Self> {
        let bucket = std::env::var("EVIDENCE_BUCKET")
            .ok()
            .filter(|b| !b.is_empty());
        if on_lambda {
            let Some(bucket) = bucket else {
                eprintln!("evidence manifests: not archived (EVIDENCE_BUCKET is not set)");
                return None;
            };
            let config = aws_config::load_from_env().await;
            return Some(Self {
                client: Client::new(&config),
                bucket,
            });
        }

        let bucket = bucket?;
        let endpoint = std::env::var("AWS_ENDPOINT_URL_S3")
            .or_else(|_| std::env::var("AWS_ENDPOINT_URL"))
            .ok()
            .filter(|url| is_loopback(url));
        let Some(endpoint) = endpoint else {
            println!(
                "evidence manifests: not archived. EVIDENCE_BUCKET is set, but no local S3 \
                 endpoint is: start the API with scripts/with-local-aws.sh to use AWS Emulator"
            );
            return None;
        };
        let config = aws_config::load_from_env().await;
        // The emulator serves buckets by path, not as subdomains of 127.0.0.1.
        let s3 = aws_sdk_s3::config::Builder::from(&config)
            .force_path_style(true)
            .build();
        let store = Self {
            client: Client::from_conf(s3),
            bucket,
        };
        match store
            .ensure_bucket(config.region().map(|r| r.as_ref()))
            .await
        {
            Ok(()) => {
                println!(
                    "evidence manifests: S3 bucket {} at {endpoint}",
                    store.bucket
                );
                Some(store)
            }
            Err(message) => {
                println!(
                    "evidence manifests: not archived, because {endpoint} could not be used: {message}"
                );
                None
            }
        }
    }

    /// Local only: create the bucket the first time.
    async fn ensure_bucket(&self, region: Option<&str>) -> Result<(), String> {
        if self
            .client
            .head_bucket()
            .bucket(&self.bucket)
            .send()
            .await
            .is_ok()
        {
            return Ok(());
        }
        let mut request = self.client.create_bucket().bucket(&self.bucket);
        if let Some(region) = region.filter(|r| *r != "us-east-1") {
            request = request.create_bucket_configuration(
                aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(region.into())
                    .build(),
            );
        }
        match request.send().await {
            Ok(_) => Ok(()),
            Err(err) if err.code() == Some("BucketAlreadyOwnedByYou") => Ok(()),
            Err(err) => Err(err.message().unwrap_or("CreateBucket failed").to_owned()),
        }
    }

    /// Stores `bytes`, whose digest is `sha256:<hex>`, once.
    pub async fn put_manifest(
        &self,
        repository_id: u64,
        run_id: &str,
        digest: &str,
        bytes: Vec<u8>,
        at: u64,
    ) -> Result<ManifestArchive, String> {
        let key = manifest_key(repository_id, run_id, digest)?;
        let checksum = checksum(digest)?;
        let result = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(&key)
            .content_type("application/json")
            .checksum_sha256(checksum)
            .if_none_match("*")
            .body(ByteStream::from(bytes))
            .send()
            .await;
        match result {
            Ok(_) => {}
            // Already stored by an earlier attempt: its key names the same
            // digest, and S3 verified those bytes when it took them.
            Err(err) if err.code() == Some("PreconditionFailed") => {}
            Err(err) => {
                return Err(err
                    .message()
                    .map_or_else(|| "S3 PutObject failed".to_owned(), str::to_owned));
            }
        }
        Ok(ManifestArchive {
            bucket: self.bucket.clone(),
            key,
            at,
        })
    }
}

/// `manifests/<repository id>/<run id>/<sha256 hex>.json`.
fn manifest_key(repository_id: u64, run_id: &str, digest: &str) -> Result<String, String> {
    let hex = hex_of(digest)?;
    if !run_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("not a run id".into());
    }
    Ok(format!("manifests/{repository_id}/{run_id}/{hex}.json"))
}

fn hex_of(digest: &str) -> Result<&str, String> {
    digest
        .strip_prefix("sha256:")
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| "not a sha256 digest".into())
}

/// The digest in the base64 form S3's `x-amz-checksum-sha256` takes.
fn checksum(digest: &str) -> Result<String, String> {
    let hex = hex_of(digest)?;
    let bytes: Vec<u8> = (0..32)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| "not a sha256 digest".to_owned())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn keys_name_the_repository_run_and_digest() {
        assert_eq!(
            manifest_key(7, "1797283000000-3f9c2a1", DIGEST).unwrap(),
            "manifests/7/1797283000000-3f9c2a1/e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855.json"
        );
        assert!(manifest_key(7, "../x", DIGEST).is_err());
        assert!(manifest_key(7, "1", "sha256:abc").is_err());
        assert!(manifest_key(7, "1", "md5:e3b0").is_err());
    }

    #[test]
    fn the_checksum_is_the_digest_in_base64() {
        // SHA-256 of nothing, as S3 writes it.
        assert_eq!(
            checksum(DIGEST).unwrap(),
            "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
        );
    }

    /// Runs against AWS Emulator when `S3_TEST=1`:
    ///
    /// ```sh
    /// ./scripts/with-local-aws.sh env S3_TEST=1 cargo test -p stackspan-api evidence
    /// ```
    ///
    /// Skipped otherwise. It refuses to run against anything but this machine,
    /// and deletes its bucket afterwards.
    #[tokio::test]
    async fn s3_evidence_store() {
        use sha2::{Digest, Sha256};
        if std::env::var("S3_TEST").as_deref() != Ok("1") {
            eprintln!("skipped: run through scripts/with-local-aws.sh with S3_TEST=1");
            return;
        }
        let endpoint = std::env::var("AWS_ENDPOINT_URL").unwrap_or_default();
        assert!(is_loopback(&endpoint), "not a local endpoint: {endpoint:?}");
        let bucket = format!("stackspan-test-{}", crate::dispatcher::now());
        // SAFETY: tests in this module don't read EVIDENCE_BUCKET concurrently.
        unsafe { std::env::set_var("EVIDENCE_BUCKET", &bucket) };
        let store = EvidenceStore::from_env(false).await.expect("local bucket");

        let bytes = br#"{"schema":1}"#.to_vec();
        let hash = Sha256::digest(&bytes);
        let digest = format!(
            "sha256:{}",
            hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        let first = store
            .put_manifest(7, "1797283000000-3f9c2a1", &digest, bytes.clone(), 1)
            .await
            .unwrap();
        // A retry of the same manifest finds it stored, and changes nothing.
        let again = store
            .put_manifest(7, "1797283000000-3f9c2a1", &digest, bytes.clone(), 2)
            .await
            .unwrap();
        assert_eq!(first.key, again.key);
        // Bytes that don't match the digest are refused by S3.
        let other = format!("sha256:{}", "0".repeat(64));
        assert!(
            store
                .put_manifest(7, "1797283000000-3f9c2a1", &other, bytes.clone(), 3)
                .await
                .is_err()
        );
        let stored = store
            .client
            .get_object()
            .bucket(&bucket)
            .key(&first.key)
            .send()
            .await
            .unwrap()
            .body
            .collect()
            .await
            .unwrap()
            .into_bytes();
        assert_eq!(stored.as_ref(), bytes.as_slice());

        for key in [first.key] {
            store
                .client
                .delete_object()
                .bucket(&bucket)
                .key(key)
                .send()
                .await
                .unwrap();
        }
        let versions = store
            .client
            .list_object_versions()
            .bucket(&bucket)
            .send()
            .await
            .unwrap();
        for v in versions.versions() {
            let _ = store
                .client
                .delete_object()
                .bucket(&bucket)
                .key(v.key().unwrap_or_default())
                .set_version_id(v.version_id().map(str::to_owned))
                .send()
                .await;
        }
        for m in versions.delete_markers() {
            let _ = store
                .client
                .delete_object()
                .bucket(&bucket)
                .key(m.key().unwrap_or_default())
                .set_version_id(m.version_id().map(str::to_owned))
                .send()
                .await;
        }
        store
            .client
            .delete_bucket()
            .bucket(&bucket)
            .send()
            .await
            .unwrap();
    }
}
