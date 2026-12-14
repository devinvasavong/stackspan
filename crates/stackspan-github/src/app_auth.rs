//! Authenticating as the GitHub App itself (not as a user).
//!
//! 1. Sign a JWT with the app's private key. It is valid for under 10 minutes.
//! 2. Trade it for an installation token, scoped to one repository with only
//!    the permissions Stackspan needs right now.

use std::time::{SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, Header, encode};
use serde::Serialize;

use crate::{GitHubAppConfig, GitHubError, Secret};

/// GitHub rejects app JWTs that live longer than 10 minutes.
const JWT_LIFETIME_SECONDS: u64 = 9 * 60;
/// Backdate `iat` to tolerate a clock that runs slightly ahead of GitHub's.
const CLOCK_SKEW_SECONDS: u64 = 60;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Claims<'a> {
    /// Issued at, in seconds since 1970.
    pub iat: u64,
    /// Expires at.
    pub exp: u64,
    /// The issuer: GitHub accepts the app's client ID here.
    pub iss: &'a str,
}

impl<'a> Claims<'a> {
    pub(crate) fn new(client_id: &'a str, now: u64) -> Self {
        Self {
            iat: now - CLOCK_SKEW_SECONDS,
            exp: now + JWT_LIFETIME_SECONDS,
            iss: client_id,
        }
    }
}

/// A signed JWT that identifies the app for the next few minutes.
pub(crate) fn app_jwt(config: &GitHubAppConfig) -> Result<Secret, GitHubError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is after 1970")
        .as_secs();
    let claims = Claims::new(&config.client_id, now);
    let token = encode(
        &Header::new(Algorithm::RS256),
        &claims,
        &config.private_key.0,
    )?;
    Ok(Secret::new(token))
}

/// An installation access token. It expires after an hour and is never stored.
#[derive(Debug)]
pub struct InstallationToken(pub(crate) Secret);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppPrivateKey;

    #[test]
    fn claims_stay_inside_githubs_ten_minute_window() {
        let claims = Claims::new("Iv1.test", 1_000_000);
        assert_eq!(claims.iat, 999_940);
        assert!(claims.exp - claims.iat <= 600);
        assert_eq!(claims.iss, "Iv1.test");
    }

    #[test]
    fn signs_a_three_part_jwt() {
        let config = GitHubAppConfig {
            app_slug: "stackspan-dev".into(),
            client_id: "Iv1.test".into(),
            client_secret: Secret::new("s"),
            private_key: AppPrivateKey::from_pem(include_bytes!(
                "../tests/fixtures/test-app-key.pem"
            ))
            .unwrap(),
        };
        let jwt = app_jwt(&config).unwrap();
        assert_eq!(jwt.expose().split('.').count(), 3);
    }
}
