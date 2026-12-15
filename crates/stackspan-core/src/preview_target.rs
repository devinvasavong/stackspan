//! Onboarding step 4 (PRD §6.1, FR-12): the isolated preview target.
//!
//! A preview target is one AWS Amplify app branch that only ever receives
//! previews. Stackspan never deploys anywhere else and never health-checks any
//! other URL (PRD §12 "Preview boundaries"), so:
//!
//! - the preview URL is derived from the app ID and branch, not typed in;
//! - the branch can't be the repository's default branch or a production name;
//! - the IAM role is a reference only. The repository's workflow assumes it
//!   through GitHub OIDC; Stackspan itself never holds AWS credentials for it.
//!
//! Like the release policy, input is parsed into [`PreviewTargetInput`] and
//! only [`PreviewTargetInput::validate`] can produce a [`PreviewTarget`].

use serde::{Deserialize, Serialize};

use crate::release_policy::{PolicyIssue, Severity};

/// Branch names that usually serve production. A preview branch must not be
/// one of these, nor the repository's default branch.
pub const PRODUCTION_BRANCHES: &[&str] =
    &["main", "master", "prod", "production", "release", "live"];

/// The repository variables `.github/workflows/stackspan-preview.yml` reads.
pub const VARIABLE_NAMES: [&str; 6] = [
    "STACKSPAN_AWS_REGION",
    "STACKSPAN_PREVIEW_ROLE_ARN",
    "STACKSPAN_AMPLIFY_APP_ID",
    "STACKSPAN_AMPLIFY_BRANCH",
    "STACKSPAN_PREVIEW_URL",
    "STACKSPAN_HEALTH_PATH",
];

/// What the form sends, before validation. Unknown fields are rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewTargetInput {
    /// e.g. `us-east-1`.
    pub region: String,
    /// The Amplify app's ID, e.g. `d1a2b3c4d5e6f7`.
    pub amplify_app_id: String,
    /// The Amplify branch that receives previews.
    pub branch: String,
    /// The role the preview workflow assumes through GitHub OIDC.
    pub role_arn: String,
    /// Path checked after each deployment, e.g. `/api/health`.
    pub health_path: String,
}

/// A target that passed every rule. Build one with [`PreviewTargetInput::validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewTarget(PreviewTargetInput);

pub struct TargetValidation {
    pub target: Option<PreviewTarget>,
    pub issues: Vec<PolicyIssue>,
}

impl PreviewTargetInput {
    /// A starting point for the form: everything the user can't know yet empty.
    pub fn starter(region: &str) -> Self {
        Self {
            region: region.into(),
            amplify_app_id: String::new(),
            branch: "stackspan-preview".into(),
            role_arn: String::new(),
            health_path: "/api/health".into(),
        }
    }

    /// Checks every field and reports every problem at once.
    /// `default_branch` is the repository's, which must never be the target.
    pub fn validate(&self, default_branch: &str) -> TargetValidation {
        let mut issues = Vec::new();
        let mut error = |field: &str, message: String| {
            issues.push(PolicyIssue {
                field: field.into(),
                severity: Severity::Error,
                message,
            })
        };

        if !is_region(&self.region) {
            error("region", "Enter an AWS region such as us-east-1.".into());
        }
        if !is_app_id(&self.amplify_app_id) {
            error(
                "amplify_app_id",
                "Enter the Amplify app ID: a “d” followed by letters and digits, as shown under App settings → General.".into(),
            );
        }
        if !is_dns_label(&self.branch) {
            error(
                "branch",
                "Use lowercase letters, digits and hyphens (63 at most), so the branch has its own preview address.".into(),
            );
        } else if self.branch.eq_ignore_ascii_case(default_branch) {
            error(
                "branch",
                format!(
                    "{default_branch} is the repository's default branch. Pick a branch used only for previews."
                ),
            );
        } else if PRODUCTION_BRANCHES.contains(&self.branch.as_str()) {
            error(
                "branch",
                format!(
                    "{} usually serves production. Pick a branch used only for previews.",
                    self.branch
                ),
            );
        }
        match role_name(&self.role_arn) {
            None => error(
                "role_arn",
                "Enter an IAM role ARN such as arn:aws:iam::123456789012:role/stackspan-preview.".into(),
            ),
            Some(name) if !name.to_ascii_lowercase().contains("preview") => issues.push(PolicyIssue {
                field: "role_arn".into(),
                severity: Severity::Warning,
                message: "Stackspan can't see this role's permissions. Make sure it can only deploy this one preview app; a name with “preview” in it helps reviewers tell.".into(),
            }),
            Some(_) => {}
        }
        if !is_health_path(&self.health_path) {
            issues.push(PolicyIssue {
                field: "health_path".into(),
                severity: Severity::Error,
                message: "Use a plain path starting with /, such as /api/health. No query string or “..”.".into(),
            });
        }

        let valid = !issues.iter().any(|i| i.severity == Severity::Error);
        TargetValidation {
            target: valid.then(|| PreviewTarget(self.clone())),
            issues,
        }
    }
}

impl PreviewTarget {
    pub fn input(&self) -> &PreviewTargetInput {
        &self.0
    }

    /// The branch's Amplify address. Derived, never typed: the only URL Stackspan
    /// will health-check for this repository.
    pub fn preview_url(&self) -> String {
        format!(
            "https://{}.{}.amplifyapp.com",
            self.0.branch, self.0.amplify_app_id
        )
    }

    /// The repository variables the preview workflow needs for this target,
    /// in [`VARIABLE_NAMES`] order.
    pub fn variables(&self) -> [(&'static str, String); 6] {
        let t = &self.0;
        [
            (VARIABLE_NAMES[0], t.region.clone()),
            (VARIABLE_NAMES[1], t.role_arn.clone()),
            (VARIABLE_NAMES[2], t.amplify_app_id.clone()),
            (VARIABLE_NAMES[3], t.branch.clone()),
            (VARIABLE_NAMES[4], self.preview_url()),
            (VARIABLE_NAMES[5], t.health_path.clone()),
        ]
    }
}

/// Sent to the dashboard: the fields plus the derived URL.
impl Serialize for PreviewTarget {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let t = &self.0;
        let mut s = serializer.serialize_struct("PreviewTarget", 6)?;
        s.serialize_field("region", &t.region)?;
        s.serialize_field("amplify_app_id", &t.amplify_app_id)?;
        s.serialize_field("branch", &t.branch)?;
        s.serialize_field("role_arn", &t.role_arn)?;
        s.serialize_field("health_path", &t.health_path)?;
        s.serialize_field("preview_url", &self.preview_url())?;
        s.end()
    }
}

/// How one repository variable compares with what the target needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VariableStatus {
    pub name: &'static str,
    pub expected: String,
    /// `None` when the repository doesn't define it.
    pub actual: Option<String>,
    pub matches: bool,
}

/// Compares the repository's variables with the target's. `actual` is every
/// variable the repository defines, as (name, value).
pub fn compare_variables(
    target: &PreviewTarget,
    actual: &[(String, String)],
) -> Vec<VariableStatus> {
    target
        .variables()
        .into_iter()
        .map(|(name, expected)| {
            let found = actual
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone());
            // The workflow treats a missing STACKSPAN_HEALTH_PATH as "/".
            let matches = match &found {
                Some(value) => *value == expected,
                None => name == "STACKSPAN_HEALTH_PATH" && expected == "/",
            };
            VariableStatus {
                name,
                expected,
                actual: found,
                matches,
            }
        })
        .collect()
}

fn is_region(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    (3..=4).contains(&parts.len())
        && parts[0].len() == 2
        && parts[..parts.len() - 1]
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase()))
        && parts[parts.len() - 1]
            .parse::<u8>()
            .is_ok_and(|n| (1..=20).contains(&n))
}

fn is_app_id(value: &str) -> bool {
    value.len() >= 2
        && value.len() <= 20
        && value.starts_with('d')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_dns_label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The role's name, if `arn` is an IAM role ARN.
fn role_name(arn: &str) -> Option<&str> {
    let rest = ["arn:aws:iam::", "arn:aws-us-gov:iam::", "arn:aws-cn:iam::"]
        .iter()
        .find_map(|prefix| arn.strip_prefix(prefix))?;
    let (account, role) = rest.split_once(":role/")?;
    if account.len() != 12 || !account.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let name = role.rsplit('/').next()?;
    let valid = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+=,.@_-/".contains(&b))
    };
    (!name.is_empty() && name.len() <= 64 && role.len() <= 512 && valid(role)).then_some(name)
}

fn is_health_path(value: &str) -> bool {
    value.starts_with('/')
        && value.len() <= 128
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_.-".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> PreviewTargetInput {
        PreviewTargetInput {
            region: "us-east-1".into(),
            amplify_app_id: "d1a2b3c4d5e6f7".into(),
            branch: "stackspan-preview".into(),
            role_arn: "arn:aws:iam::123456789012:role/stackspan-preview".into(),
            health_path: "/api/health".into(),
        }
    }

    fn errors(input: &PreviewTargetInput) -> Vec<String> {
        input
            .validate("main")
            .issues
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| i.field)
            .collect()
    }

    #[test]
    fn a_valid_target_derives_its_url_and_variables() {
        let target = input().validate("main").target.unwrap();
        assert_eq!(
            target.preview_url(),
            "https://stackspan-preview.d1a2b3c4d5e6f7.amplifyapp.com"
        );
        assert_eq!(
            target.variables()[4],
            ("STACKSPAN_PREVIEW_URL", target.preview_url())
        );
        let json = serde_json::to_value(&target).unwrap();
        assert_eq!(json["preview_url"], target.preview_url());
    }

    #[test]
    fn production_branches_are_refused() {
        for branch in ["main", "production", "prod", "trunk"] {
            let mut t = input();
            t.branch = branch.into();
            // "trunk" is refused only because it is this repository's default branch.
            let issues = t
                .validate(if branch == "trunk" { "trunk" } else { "main" })
                .issues;
            assert!(
                issues
                    .iter()
                    .any(|i| i.field == "branch" && i.severity == Severity::Error),
                "{branch}"
            );
        }
    }

    #[test]
    fn malformed_fields_are_all_reported_at_once() {
        let bad = PreviewTargetInput {
            region: "us_west_2".into(),
            amplify_app_id: "D1/../x".into(),
            branch: "feature/x".into(),
            role_arn: "arn:aws:iam::123:role/x".into(),
            health_path: "https://evil.example/".into(),
        };
        assert_eq!(
            errors(&bad),
            [
                "region",
                "amplify_app_id",
                "branch",
                "role_arn",
                "health_path"
            ]
        );
        assert!(bad.validate("main").target.is_none());
    }

    #[test]
    fn accepts_real_region_and_role_shapes() {
        for region in [
            "us-east-1",
            "ap-southeast-2",
            "us-gov-west-1",
            "eu-central-1",
        ] {
            let mut t = input();
            t.region = region.into();
            assert!(errors(&t).is_empty(), "{region}");
        }
        let mut t = input();
        t.role_arn = "arn:aws:iam::123456789012:role/ci/stackspan-preview-deployer".into();
        assert!(errors(&t).is_empty());
        for path in ["/api/health?x=1", "/../etc", "health"] {
            t.health_path = path.into();
            assert_eq!(errors(&t), ["health_path"], "{path}");
        }
    }

    #[test]
    fn a_role_without_preview_in_its_name_is_a_warning() {
        let mut t = input();
        t.role_arn = "arn:aws:iam::123456789012:role/github-actions".into();
        let validation = t.validate("main");
        assert!(validation.target.is_some());
        assert_eq!(validation.issues.len(), 1);
        assert_eq!(validation.issues[0].severity, Severity::Warning);
    }

    #[test]
    fn compares_repository_variables() {
        let target = input().validate("main").target.unwrap();
        let mut actual: Vec<(String, String)> = target
            .variables()
            .iter()
            .map(|(n, v)| (n.to_string(), v.clone()))
            .collect();
        assert!(
            compare_variables(&target, &actual)
                .iter()
                .all(|v| v.matches)
        );

        actual.retain(|(n, _)| n != "STACKSPAN_AWS_REGION");
        actual[0].1 = "arn:aws:iam::123456789012:role/other".into();
        let report = compare_variables(&target, &actual);
        let wrong: Vec<_> = report
            .iter()
            .filter(|v| !v.matches)
            .map(|v| v.name)
            .collect();
        assert_eq!(
            wrong,
            ["STACKSPAN_AWS_REGION", "STACKSPAN_PREVIEW_ROLE_ARN"]
        );
        assert_eq!(report[0].actual, None);
    }

    #[test]
    fn a_missing_health_path_means_root() {
        let mut t = input();
        t.health_path = "/".into();
        let target = t.validate("main").target.unwrap();
        let report = compare_variables(&target, &[]);
        assert!(
            report
                .iter()
                .find(|v| v.name == "STACKSPAN_HEALTH_PATH")
                .unwrap()
                .matches
        );
    }
}
