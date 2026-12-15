use serde::Deserialize;
use url::Url;

/// The GitHub page where a user picks repositories and installs the app.
///
/// `state` comes back unchanged on the redirect to the callback URL.
pub fn install_url(app_slug: &str, state: &str) -> Url {
    let mut url = Url::parse("https://github.com").expect("static URL is valid");
    // path_segments_mut escapes each segment, so an odd slug can't change the path.
    url.path_segments_mut()
        .expect("an https URL has a path")
        .extend(["apps", app_slug, "installations", "new"]);
    url.query_pairs_mut().append_pair("state", state);
    url
}

/// The GitHub page where a user signs in to the app without installing it again.
///
/// GitHub returns to the app's first callback URL with a `code` and `state`,
/// and no installation id.
pub fn sign_in_url(client_id: &str, state: &str) -> Url {
    let mut url =
        Url::parse("https://github.com/login/oauth/authorize").expect("static URL is valid");
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("state", state);
    url
}

/// Query parameters GitHub sends to the callback URL after an install or a sign-in.
///
/// Every field is optional because GitHub omits some of them depending on
/// `setup_action`, and anyone can call the URL by hand.
#[derive(Debug, Clone, Deserialize)]
pub struct SetupCallback {
    pub code: Option<String>,
    pub installation_id: Option<u64>,
    pub setup_action: Option<SetupAction>,
    pub state: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupAction {
    /// The app was installed.
    Install,
    /// The user changed which repositories the app can access.
    Update,
    /// The user asked an organization owner to approve the install. No
    /// installation exists yet.
    Request,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_install_url() {
        let url = install_url("stackspan-dev", "abc123");
        assert_eq!(
            url.as_str(),
            "https://github.com/apps/stackspan-dev/installations/new?state=abc123"
        );
    }

    #[test]
    fn builds_the_sign_in_url() {
        assert_eq!(
            sign_in_url("Iv1.a&b", "abc123").as_str(),
            "https://github.com/login/oauth/authorize?client_id=Iv1.a%26b&state=abc123"
        );
    }

    #[test]
    fn escapes_the_slug() {
        let url = install_url("../evil", "s");
        assert!(url.path().starts_with("/apps/"));
        assert!(url.path().ends_with("/installations/new"));
        assert!(!url.path().contains("/../"));
    }
}
