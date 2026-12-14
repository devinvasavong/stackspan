use std::fmt;

use jsonwebtoken::EncodingKey;

use crate::GitHubError;

/// A string that must never be printed. `{:?}` shows `[redacted]`, so a stray
/// `dbg!` or error log can't leak it.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Call this only at the point where the value is sent to GitHub.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// The GitHub App's private key, parsed once at startup. It signs the JWTs the
/// app uses to authenticate as itself.
#[derive(Clone)]
pub struct AppPrivateKey(pub(crate) EncodingKey);

impl AppPrivateKey {
    /// Accepts the `.pem` file GitHub generates (PKCS#1) or a PKCS#8 key.
    pub fn from_pem(pem: &[u8]) -> Result<Self, GitHubError> {
        EncodingKey::from_rsa_pem(pem)
            .map(Self)
            .map_err(|_| GitHubError::InvalidPrivateKey)
    }
}

impl fmt::Debug for AppPrivateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Settings from the GitHub App's settings page.
#[derive(Debug, Clone)]
pub struct GitHubAppConfig {
    /// The app's URL name: `github.com/apps/<slug>`.
    pub app_slug: String,
    pub client_id: String,
    pub client_secret: Secret,
    pub private_key: AppPrivateKey,
}

impl GitHubAppConfig {
    /// Reads `GITHUB_APP_SLUG`, `GITHUB_CLIENT_ID`, `GITHUB_CLIENT_SECRET`, and
    /// the private key from `GITHUB_APP_PRIVATE_KEY_PATH` (a `.pem` file, for
    /// local use) or `GITHUB_APP_PRIVATE_KEY` (the PEM text, for Lambda).
    pub fn from_env() -> Result<Self, GitHubError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// The same settings, read through `get`: the API passes one that checks
    /// AWS Secrets Manager's values before the environment.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, GitHubError> {
        let required = |name: &'static str| {
            get(name)
                .filter(|value| !value.trim().is_empty())
                .ok_or(GitHubError::MissingConfig(name))
        };
        Ok(Self {
            app_slug: required("GITHUB_APP_SLUG")?,
            client_id: required("GITHUB_CLIENT_ID")?,
            client_secret: Secret::new(required("GITHUB_CLIENT_SECRET")?),
            private_key: private_key(&required)?,
        })
    }
}

fn private_key(
    required: &impl Fn(&'static str) -> Result<String, GitHubError>,
) -> Result<AppPrivateKey, GitHubError> {
    if let Ok(path) = required("GITHUB_APP_PRIVATE_KEY_PATH") {
        let pem = std::fs::read(&path).map_err(|_| GitHubError::InvalidPrivateKey)?;
        return AppPrivateKey::from_pem(&pem);
    }
    let pem = required("GITHUB_APP_PRIVATE_KEY")
        .map_err(|_| GitHubError::MissingConfig("GITHUB_APP_PRIVATE_KEY_PATH"))?;
    // Single-line environment values often carry "\n" instead of real newlines.
    AppPrivateKey::from_pem(pem.replace("\\n", "\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_secrets() {
        let config = GitHubAppConfig {
            app_slug: "stackspan-dev".into(),
            client_id: "Iv1.abc".into(),
            client_secret: Secret::new("super-secret-value"),
            private_key: AppPrivateKey::from_pem(include_bytes!(
                "../tests/fixtures/test-app-key.pem"
            ))
            .unwrap(),
        };
        let printed = format!("{config:?}");
        assert!(!printed.contains("super-secret-value"));
        assert!(printed.contains("[redacted]"));
        assert!(!printed.contains("BEGIN"));
    }

    #[test]
    fn rejects_a_key_that_is_not_pem() {
        assert!(matches!(
            AppPrivateKey::from_pem(b"not a key"),
            Err(GitHubError::InvalidPrivateKey)
        ));
    }
}
