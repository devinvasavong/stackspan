//! A signed cookie that remembers which repository this browser just connected.
//!
//! It is not a login. It proves the browser finished a verified install of this
//! repository in the last hour, so later onboarding steps know which repository
//! to act on without trusting an id from the URL. GitHub is the only
//! identity: there are no Stackspan accounts (PRD §10).
//!
//! A second cookie, [`RepositoryChoices`], lists the repositories GitHub said the
//! same person can reach through the app, so they can pick or switch without
//! signing in again. Both end at the same time.
//!
//! Format: `base64url(json) "." base64url(hmac_sha256(json))`. Anyone can read
//! the payload; nobody without the key can change it.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::Sha256;

pub const SESSION_COOKIE: &str = "stackspan_session";
pub const CHOICES_COOKIE: &str = "stackspan_choices";
pub const SESSION_LIFETIME_SECONDS: u64 = 60 * 60;
/// Signed ahead of the choices' payload, so neither cookie can pass as the other.
const CHOICES_DOMAIN: &[u8] = b"stackspan_choices:";
/// Browsers drop cookies over 4096 bytes. Base64 turns this many bytes of JSON
/// into 3600, which leaves room for the signature and attributes.
const MAX_CHOICES_BYTES: usize = 2700;
const MIN_SECRET_BYTES: usize = 32;

type HmacSha256 = Hmac<Sha256>;

/// What a session remembers. Everything here was verified with GitHub when the
/// session was created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardingSession {
    pub installation_id: u64,
    pub repository_id: u64,
    /// `owner/name`.
    pub repository: String,
    pub default_branch: String,
    /// GitHub login of the person who connected the repository.
    pub login: String,
    /// Seconds since 1970.
    pub expires_at: u64,
}

impl OnboardingSession {
    pub fn new(
        installation_id: u64,
        repository_id: u64,
        repository: String,
        default_branch: String,
        login: String,
    ) -> Self {
        Self {
            installation_id,
            repository_id,
            repository,
            default_branch,
            login,
            expires_at: now() + SESSION_LIFETIME_SECONDS,
        }
    }
}

/// The repositories a signed-in person can connect. Everything here was verified
/// with GitHub when they signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryChoices {
    pub login: String,
    pub expires_at: u64,
    pub repositories: Vec<Choice>,
    /// There were more than fit in a cookie.
    pub more: bool,
}

/// Installation id, repository id, `owner/name`, default branch. A tuple, so the
/// cookie doesn't repeat the field names for each repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice(pub u64, pub u64, pub String, pub String);

impl RepositoryChoices {
    /// Keeps as many repositories, in order, as fit in a cookie.
    pub fn new(login: String, repositories: impl IntoIterator<Item = Choice>) -> Self {
        let mut choices = Self {
            login,
            expires_at: now() + SESSION_LIFETIME_SECONDS,
            repositories: Vec::new(),
            more: false,
        };
        let mut used = json_len(&choices);
        for repository in repositories {
            used += json_len(&repository) + 1;
            if used > MAX_CHOICES_BYTES {
                choices.more = true;
                break;
            }
            choices.repositories.push(repository);
        }
        choices
    }

    /// A session for one of the choices. It ends when they do: switching
    /// repositories doesn't extend a sign-in.
    pub fn session(&self, repository_id: u64) -> Option<OnboardingSession> {
        let Choice(installation_id, _, repository, default_branch) =
            self.repositories.iter().find(|c| c.1 == repository_id)?;
        Some(OnboardingSession {
            installation_id: *installation_id,
            repository_id,
            repository: repository.clone(),
            default_branch: default_branch.clone(),
            login: self.login.clone(),
            expires_at: self.expires_at,
        })
    }
}

/// The HMAC key. Debug output never shows it.
#[derive(Clone)]
pub struct SessionKey(Vec<u8>);

impl fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionKey([redacted])")
    }
}

impl SessionKey {
    pub fn new(secret: &[u8]) -> Result<Self, String> {
        if secret.len() < MIN_SECRET_BYTES {
            return Err(format!(
                "SESSION_SECRET must be at least {MIN_SECRET_BYTES} bytes"
            ));
        }
        Ok(Self(secret.to_vec()))
    }

    /// From `SESSION_SECRET`'s value. Locally a missing secret falls back to a random
    /// key, so sessions simply end when the server restarts. On Lambda it is
    /// required, because each instance would otherwise have its own key.
    pub fn from_value(secret: Option<String>, required: bool) -> Result<Self, String> {
        match secret.filter(|s| !s.is_empty()) {
            Some(secret) => Self::new(secret.as_bytes()),
            None if required => Err("SESSION_SECRET is not set".into()),
            None => {
                let mut bytes = [0u8; MIN_SECRET_BYTES];
                getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
                eprintln!("SESSION_SECRET not set: using a random key until the server restarts");
                Ok(Self(bytes.to_vec()))
            }
        }
    }

    fn mac(&self) -> HmacSha256 {
        HmacSha256::new_from_slice(&self.0).expect("HMAC accepts keys of any length")
    }

    pub fn encode(&self, session: &OnboardingSession) -> String {
        self.sign(b"", session)
    }

    /// `None` for anything tampered with, malformed or expired.
    pub fn decode(&self, value: &str) -> Option<OnboardingSession> {
        self.decode_at(value, now())
    }

    fn decode_at(&self, value: &str, now: u64) -> Option<OnboardingSession> {
        let session: OnboardingSession = self.open(b"", value)?;
        (session.expires_at > now).then_some(session)
    }

    pub fn encode_choices(&self, choices: &RepositoryChoices) -> String {
        self.sign(CHOICES_DOMAIN, choices)
    }

    /// `None` for anything tampered with, malformed or expired.
    pub fn decode_choices(&self, value: &str) -> Option<RepositoryChoices> {
        let choices: RepositoryChoices = self.open(CHOICES_DOMAIN, value)?;
        (choices.expires_at > now()).then_some(choices)
    }

    fn sign(&self, domain: &[u8], value: &impl Serialize) -> String {
        let payload = serde_json::to_vec(value).expect("cookies serialize");
        let mut mac = self.mac();
        mac.update(domain);
        mac.update(&payload);
        let tag = mac.finalize().into_bytes();
        format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(&payload),
            URL_SAFE_NO_PAD.encode(tag)
        )
    }

    fn open<T: DeserializeOwned>(&self, domain: &[u8], value: &str) -> Option<T> {
        let (payload, tag) = value.split_once('.')?;
        let payload = URL_SAFE_NO_PAD.decode(payload).ok()?;
        let tag = URL_SAFE_NO_PAD.decode(tag).ok()?;
        let mut mac = self.mac();
        mac.update(domain);
        mac.update(&payload);
        // verify_slice compares in constant time.
        mac.verify_slice(&tag).ok()?;
        serde_json::from_slice(&payload).ok()
    }
}

fn json_len(value: &impl Serialize) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX / 2, |json| json.len())
}

/// The `Set-Cookie` value for either cookie. It lasts until `expires_at`; an empty
/// `value` deletes it. `Path=/` because every onboarding route (`/github/*`,
/// `/session`, `/repositories/*`) reads them.
pub fn cookie(name: &str, value: &str, expires_at: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    let max_age = if value.is_empty() {
        0
    } else {
        expires_at.saturating_sub(now())
    };
    format!("{name}={value}; Max-Age={max_age}; Path=/; HttpOnly; SameSite=Lax{secure}")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is after 1970")
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SessionKey {
        SessionKey::new(&[7u8; 32]).unwrap()
    }

    fn session() -> OnboardingSession {
        OnboardingSession::new(
            42,
            7,
            "octo/storefront".into(),
            "main".into(),
            "octo".into(),
        )
    }

    #[test]
    fn round_trips() {
        let encoded = key().encode(&session());
        assert_eq!(key().decode(&encoded), Some(session()));
    }

    #[test]
    fn rejects_a_changed_payload() {
        let encoded = key().encode(&session());
        let (_, tag) = encoded.split_once('.').unwrap();
        let mut forged = session();
        forged.repository_id = 8;
        let forged_payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&forged).unwrap());
        assert_eq!(key().decode(&format!("{forged_payload}.{tag}")), None);
    }

    #[test]
    fn rejects_another_key_and_expired_sessions() {
        let encoded = key().encode(&session());
        let other = SessionKey::new(&[9u8; 32]).unwrap();
        assert_eq!(other.decode(&encoded), None);
        assert_eq!(key().decode_at(&encoded, session().expires_at + 1), None);
        assert_eq!(key().decode("garbage"), None);
    }

    fn choices(count: u64) -> RepositoryChoices {
        RepositoryChoices::new(
            "octo".into(),
            (1..=count).map(|id| Choice(42, id, format!("octo/repository-{id}"), "main".into())),
        )
    }

    #[test]
    fn a_choice_becomes_a_session_that_ends_with_the_sign_in() {
        let mut choices = choices(3);
        choices.expires_at -= 1800;
        let decoded = key().decode_choices(&key().encode_choices(&choices));
        assert_eq!(decoded.as_ref(), Some(&choices));

        let session = choices.session(2).unwrap();
        assert_eq!(
            (session.repository.as_str(), session.installation_id),
            ("octo/repository-2", 42)
        );
        assert_eq!(session.expires_at, choices.expires_at);
        assert_eq!(choices.session(4), None);
    }

    #[test]
    fn neither_cookie_passes_as_the_other() {
        assert_eq!(key().decode(&key().encode_choices(&choices(1))), None);
        assert_eq!(key().decode_choices(&key().encode(&session())), None);
        // Not even with a payload of the right shape.
        let unscoped = key().sign(b"", &choices(1));
        assert_eq!(key().decode_choices(&unscoped), None);
    }

    #[test]
    fn choices_always_fit_in_a_cookie() {
        let few = choices(10);
        assert!(few.repositories.len() == 10 && !few.more);
        let many = choices(500);
        assert!(many.repositories.len() > 30 && many.more);
        let value = key().encode_choices(&many);
        let set = cookie(CHOICES_COOKIE, &value, many.expires_at, true);
        assert!(set.len() < 4096, "{} bytes", set.len());
    }

    #[test]
    fn short_secrets_are_refused() {
        assert!(SessionKey::new(b"too short").is_err());
    }
}
