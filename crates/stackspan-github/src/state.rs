use subtle::ConstantTimeEq;

use crate::GitHubError;

/// A one-time CSRF token for the install flow.
///
/// The API puts it in a cookie and in the install URL. GitHub hands it back on
/// the redirect, and the two must match. That proves the redirect belongs to a
/// flow this browser started, not a link someone else crafted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallState(String);

impl InstallState {
    /// 32 random bytes from the operating system, hex-encoded (64 characters).
    pub fn generate() -> Result<Self, GitHubError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)?;
        let hex = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(Self(hex))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Compares in constant time, so response timing reveals nothing about the
    /// expected value.
    pub fn matches(expected: &str, received: &str) -> bool {
        !expected.is_empty() && bool::from(expected.as_bytes().ct_eq(received.as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_states_are_unique_and_hex() {
        let a = InstallState::generate().unwrap();
        let b = InstallState::generate().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.as_str().len(), 64);
        assert!(a.as_str().chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn matching_requires_equal_non_empty_values() {
        assert!(InstallState::matches("abc", "abc"));
        assert!(!InstallState::matches("abc", "abd"));
        assert!(!InstallState::matches("abc", "abcd"));
        assert!(!InstallState::matches("", ""));
    }
}
