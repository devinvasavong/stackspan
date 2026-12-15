//! A signed cookie that remembers which repository this browser just connected.
//!
//! It is not a login. It proves the browser finished a verified install of this
//! repository in the last hour, so later onboarding steps know which repository
//! to act on without trusting an id from the URL. GitHub is the only
//! identity: there are no Stackspan accounts (PRD §10).
//!
//! Format: `base64url(json) "." base64url(hmac_sha256(json))`. Anyone can read
//! the payload; nobody without the key can change it.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

pub const SESSION_COOKIE: &str = "stackspan_session";
pub const SESSION_LIFETIME_SECONDS: u64 = 60 * 60;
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
        let payload = serde_json::to_vec(session).expect("the session serializes");
        let mut mac = self.mac();
        mac.update(&payload);
        let tag = mac.finalize().into_bytes();
        format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(&payload),
            URL_SAFE_NO_PAD.encode(tag)
        )
    }

    /// `None` for anything tampered with, malformed or expired.
    pub fn decode(&self, value: &str) -> Option<OnboardingSession> {
        self.decode_at(value, now())
    }

    fn decode_at(&self, value: &str, now: u64) -> Option<OnboardingSession> {
        let (payload, tag) = value.split_once('.')?;
        let payload = URL_SAFE_NO_PAD.decode(payload).ok()?;
        let tag = URL_SAFE_NO_PAD.decode(tag).ok()?;
        let mut mac = self.mac();
        mac.update(&payload);
        // verify_slice compares in constant time.
        mac.verify_slice(&tag).ok()?;
        let session: OnboardingSession = serde_json::from_slice(&payload).ok()?;
        (session.expires_at > now).then_some(session)
    }
}

/// The `Set-Cookie` value. `max_age` 0 deletes the cookie. `Path=/` because
/// every onboarding route (`/github/*`, `/session`, `/repositories/*`) reads it.
pub fn session_cookie(value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={value}; Max-Age={max_age}; Path=/; HttpOnly; SameSite=Lax{secure}")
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

    #[test]
    fn short_secrets_are_refused() {
        assert!(SessionKey::new(b"too short").is_err());
    }
}
