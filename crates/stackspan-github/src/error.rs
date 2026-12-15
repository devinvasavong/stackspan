use thiserror::Error;

/// Everything that can go wrong while talking to GitHub.
///
/// Messages never include tokens or secrets, so they are safe to log.
#[derive(Debug, Error)]
pub enum GitHubError {
    #[error("missing configuration: {0}")]
    MissingConfig(&'static str),

    #[error("the GitHub App private key could not be read; expected an RSA key in PEM format")]
    InvalidPrivateKey,

    #[error("could not sign the GitHub App token")]
    Jwt(#[from] jsonwebtoken::errors::Error),

    #[error("repository name {0:?} is not in owner/name form")]
    InvalidRepositoryName(String),

    #[error("{0:?} is not a GitHub login")]
    InvalidLogin(String),

    #[error("{0:?} is not a full commit SHA")]
    InvalidCommit(String),

    /// GitHub returns OAuth errors with a 200 status and an `error` field.
    #[error("GitHub rejected the authorization code ({0})")]
    OAuth(String),

    #[error("installation {0} is not accessible to this GitHub user")]
    InstallationNotAccessible(u64),

    #[error("GitHub returned {status} for {endpoint}")]
    Api { status: u16, endpoint: String },

    #[error("{0} is larger than Stackspan reads")]
    FileTooLarge(String),

    #[error("{0} is not UTF-8 text")]
    NotText(String),

    #[error("could not reach GitHub")]
    Transport(#[from] reqwest::Error),

    #[error("could not generate a random state token")]
    Random(#[from] getrandom::Error),
}
