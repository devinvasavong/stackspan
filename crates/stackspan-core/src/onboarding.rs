//! Repository onboarding rules (PRD §6.1 step 3, FR-01).
//!
//! Stackspan only dispatches workflows it trusts, so a repository must contain
//! these files on its default branch before it can be connected. This module
//! decides what is required and whether a repository passes; it never talks to
//! GitHub itself.

use serde::Serialize;

/// A file a repository must contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateRequirement {
    pub path: &'static str,
    /// What Stackspan uses the file for.
    pub purpose: &'static str,
    /// What to do when it is missing.
    pub remedy: &'static str,
}

/// Every file a connected repository needs. `&'static` means the data is
/// compiled into the binary and lives for the whole program.
pub const REQUIRED_TEMPLATES: &[TemplateRequirement] = &[
    TemplateRequirement {
        path: ".github/workflows/stackspan-ci.yml",
        purpose: "Build, unit tests, dependency scan and integration tests",
        remedy: "Copy templates/repository/.github/workflows/stackspan-ci.yml from the Stackspan repository to the default branch.",
    },
    TemplateRequirement {
        path: ".github/workflows/stackspan-preview.yml",
        purpose: "Preview deployment and health check",
        remedy: "Copy templates/repository/.github/workflows/stackspan-preview.yml from the Stackspan repository to the default branch.",
    },
    TemplateRequirement {
        path: "stackspan.policy.yml",
        purpose: "Release policy: required checks, conditions, approval and limits",
        remedy: "Copy templates/repository/stackspan.policy.yml from the Stackspan repository to the root of the default branch.",
    },
];

/// The result of checking one repository against [`REQUIRED_TEMPLATES`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TemplateReport {
    /// The branch that was checked: the repository's default branch.
    pub branch: String,
    /// True only when every required file is present.
    pub ready: bool,
    pub files: Vec<TemplateStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TemplateStatus {
    pub path: &'static str,
    pub purpose: &'static str,
    pub present: bool,
    /// Only set when the file is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<&'static str>,
}

impl TemplateReport {
    /// Builds the report. `is_present` answers, for each required path,
    /// whether the file exists. Passing a closure keeps this function free of
    /// any I/O, so it is trivial to test.
    pub fn build(branch: impl Into<String>, is_present: impl Fn(&str) -> bool) -> Self {
        let files: Vec<TemplateStatus> = REQUIRED_TEMPLATES
            .iter()
            .map(|requirement| {
                let present = is_present(requirement.path);
                TemplateStatus {
                    path: requirement.path,
                    purpose: requirement.purpose,
                    present,
                    remedy: (!present).then_some(requirement.remedy),
                }
            })
            .collect();
        Self {
            branch: branch.into(),
            ready: files.iter().all(|file| file.present),
            files,
        }
    }

    /// Paths of the files still missing.
    pub fn missing(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.files.iter().filter(|f| !f.present).map(|f| f.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_when_every_template_is_present() {
        let report = TemplateReport::build("main", |_| true);
        assert!(report.ready);
        assert_eq!(report.files.len(), REQUIRED_TEMPLATES.len());
        assert!(report.files.iter().all(|f| f.remedy.is_none()));
    }

    #[test]
    fn lists_missing_templates_with_a_remedy() {
        let report = TemplateReport::build("main", |path| path != "stackspan.policy.yml");
        assert!(!report.ready);
        assert_eq!(
            report.missing().collect::<Vec<_>>(),
            ["stackspan.policy.yml"]
        );
        let missing = report.files.iter().find(|f| !f.present).unwrap();
        assert!(missing.remedy.is_some());
    }

    #[test]
    fn nothing_present_means_nothing_ready() {
        let report = TemplateReport::build("trunk", |_| false);
        assert!(!report.ready);
        assert_eq!(report.branch, "trunk");
        assert_eq!(report.missing().count(), REQUIRED_TEMPLATES.len());
    }
}
