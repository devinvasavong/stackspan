//! GitHub webhook deliveries (PRD FR-02): signature check and the parts of a
//! `pull_request` event a run needs. No I/O here, so all of it is unit tested.

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// True when `header` (`X-Hub-Signature-256`, `sha256=<hex>`) is the HMAC of
/// `body` under `secret`. The comparison runs in constant time.
pub fn signature_matches(secret: &[u8], body: &[u8], header: &str) -> bool {
    let Some(expected) = header.strip_prefix("sha256=").and_then(decode_hex) else {
        return false;
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC takes any key length");
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 64 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// A pull request update that starts a run against `head_sha`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequestEvent {
    pub repository_id: u64,
    pub repository: String,
    pub number: u64,
    pub action: String,
    pub title: String,
    pub head_sha: String,
    pub head_ref: String,
    pub sender: String,
    /// The GitHub App installation that sent it; tokens for analysis come
    /// from it. 0 for events saved before this was recorded.
    #[serde(default)]
    pub installation_id: u64,
    /// Workflows are dispatched on this branch: the trusted revision.
    #[serde(default)]
    pub default_branch: String,
    /// For a push (`synchronize`), the head commit before it.
    #[serde(default)]
    pub before_sha: Option<String>,
    /// Start a new run even if this head already has one: a public demo
    /// launch checks the same commit again.
    #[serde(default)]
    pub rerun: bool,
}

/// What a `pull_request` delivery means for Stackspan.
#[derive(Debug, PartialEq)]
pub enum PullRequestDelivery {
    /// New code to check: opened, pushed to, reopened or marked ready.
    Run(Box<PullRequestEvent>),
    /// Any other action (labeled, closed, …): acknowledged, nothing to do.
    Ignored(String),
}

/// Actions that put a new head commit in front of reviewers.
const RUN_ACTIONS: [&str; 4] = ["opened", "synchronize", "reopened", "ready_for_review"];

#[derive(Deserialize)]
struct Payload {
    action: String,
    /// Only on `synchronize`: the head before the push.
    #[serde(default)]
    before: Option<String>,
    pull_request: PullRequest,
    repository: Repository,
    sender: Login,
    installation: Option<Installation>,
}
#[derive(Deserialize)]
struct Installation {
    id: u64,
}
#[derive(Deserialize)]
struct PullRequest {
    number: u64,
    title: String,
    head: Head,
}
#[derive(Deserialize)]
struct Head {
    sha: String,
    #[serde(rename = "ref")]
    branch: String,
}
#[derive(Deserialize)]
struct Repository {
    id: u64,
    full_name: String,
    #[serde(default)]
    default_branch: String,
}
#[derive(Deserialize)]
struct Login {
    login: String,
}

/// Parses a `pull_request` payload. `None` when it isn't one, or the head SHA
/// isn't a full 40-character commit id (a run must pin an exact commit).
pub fn parse_pull_request(body: &[u8]) -> Option<PullRequestDelivery> {
    let payload: Payload = serde_json::from_slice(body).ok()?;
    let sha = &payload.pull_request.head.sha;
    if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    if !RUN_ACTIONS.contains(&payload.action.as_str()) {
        return Some(PullRequestDelivery::Ignored(payload.action));
    }
    let before_sha = payload
        .before
        .filter(|before| {
            payload.action == "synchronize"
                && before.len() == 40
                && before.bytes().all(|b| b.is_ascii_hexdigit())
                && before.bytes().any(|b| b != b'0')
        })
        .map(|before| before.to_ascii_lowercase());
    Some(PullRequestDelivery::Run(Box::new(PullRequestEvent {
        repository_id: payload.repository.id,
        repository: payload.repository.full_name,
        default_branch: payload.repository.default_branch,
        number: payload.pull_request.number,
        action: payload.action,
        title: payload.pull_request.title,
        head_sha: sha.to_ascii_lowercase(),
        head_ref: payload.pull_request.head.branch,
        sender: payload.sender.login,
        installation_id: payload.installation.map_or(0, |i| i.id),
        before_sha,
        rerun: false,
    })))
}

/// A finished workflow run: which one to read. The result itself is always
/// read from GitHub's API, never taken from the delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRunEvent {
    pub repository_id: u64,
    pub workflow_run_id: u64,
    pub installation_id: u64,
}

/// Parses a `workflow_run` payload. `Some(None)` for an action Stackspan doesn't
/// act on (requested, in_progress); `None` when it isn't a payload at all.
pub fn parse_workflow_run(body: &[u8]) -> Option<Option<WorkflowRunEvent>> {
    #[derive(Deserialize)]
    struct Payload {
        action: String,
        workflow_run: Run,
        repository: Repository,
        installation: Option<Installation>,
    }
    #[derive(Deserialize)]
    struct Run {
        id: u64,
    }
    #[derive(Deserialize)]
    struct Repository {
        id: u64,
    }
    #[derive(Deserialize)]
    struct Installation {
        id: u64,
    }
    let payload: Payload = serde_json::from_slice(body).ok()?;
    if payload.action != "completed" {
        return Some(None);
    }
    Some(Some(WorkflowRunEvent {
        repository_id: payload.repository.id,
        workflow_run_id: payload.workflow_run.id,
        installation_id: payload.installation.map_or(0, |i| i.id),
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sign(secret: &[u8], body: &[u8]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).unwrap();
        mac.update(body);
        let bytes = mac.finalize().into_bytes();
        format!(
            "sha256={}",
            bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
        )
    }

    /// A push (`synchronize`) always comes from `aaaa…`.
    pub fn payload(action: &str, number: u64, sha: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "action": action,
            "before": "a".repeat(40),
            "pull_request": { "number": number, "title": "Add search", "head": { "sha": sha, "ref": "feature/search" } },
            "repository": { "id": 7, "full_name": "octo/app", "default_branch": "main" },
            "sender": { "login": "octo" },
            "installation": { "id": 42 }
        }))
        .unwrap()
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn only_the_right_secret_and_body_match() {
        let body = payload("opened", 1, SHA);
        let header = sign(b"s3cret", &body);
        assert!(signature_matches(b"s3cret", &body, &header));
        assert!(!signature_matches(b"other", &body, &header));
        assert!(!signature_matches(b"s3cret", b"{}", &header));
        assert!(!signature_matches(
            b"s3cret",
            &body,
            &header.replace("sha256=", "sha1=")
        ));
        assert!(!signature_matches(b"s3cret", &body, "sha256=zz"));
        assert!(!signature_matches(b"s3cret", &body, ""));
    }

    #[test]
    fn run_actions_pin_the_head_commit() {
        let Some(PullRequestDelivery::Run(event)) =
            parse_pull_request(&payload("synchronize", 4, SHA))
        else {
            panic!("synchronize starts a run");
        };
        assert_eq!(
            (event.repository_id, event.number, event.head_sha.as_str()),
            (7, 4, SHA)
        );
        assert_eq!(event.head_ref, "feature/search");
        assert_eq!(event.before_sha, Some("a".repeat(40)));
        assert_eq!(
            parse_pull_request(&payload("labeled", 4, SHA)),
            Some(PullRequestDelivery::Ignored("labeled".into()))
        );
        assert_eq!(parse_pull_request(&payload("opened", 4, "abc123")), None);
        assert_eq!(parse_pull_request(b"{\"zen\":\"hi\"}"), None);
    }

    #[test]
    fn only_a_push_has_a_before_commit() {
        let Some(PullRequestDelivery::Run(opened)) = parse_pull_request(&payload("opened", 4, SHA))
        else {
            panic!("opened starts a run");
        };
        assert_eq!(opened.before_sha, None);
        // A branch's first push reports zeros: there's no commit before it.
        let mut body: serde_json::Value =
            serde_json::from_slice(&payload("synchronize", 4, SHA)).unwrap();
        body["before"] = "0".repeat(40).into();
        let Some(PullRequestDelivery::Run(first)) =
            parse_pull_request(&serde_json::to_vec(&body).unwrap())
        else {
            panic!("synchronize starts a run");
        };
        assert_eq!(first.before_sha, None);
    }
}
