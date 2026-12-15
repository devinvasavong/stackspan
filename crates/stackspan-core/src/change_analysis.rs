//! Deterministic change analysis (PRD FR-03): which policy conditions a pull
//! request's changed files trigger, with the files as evidence, and what the
//! analysis could not see. Pure: the caller fetches the file list.

use serde::{Deserialize, Serialize};

/// Most files one analysis reads. GitHub lists up to 3000; past this the
/// analysis says what it skipped instead of guessing.
pub const MAX_FILES: usize = 300;

/// One changed file as GitHub reports it (no patch text is kept).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    /// added, removed, modified, renamed, copied, changed or unchanged.
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
    pub previous_path: Option<String>,
}

/// What a file is, for reading the list; only conditions gate a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Migration,
    Dependency,
    Workflow,
    Test,
    Docs,
    Source,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassifiedFile {
    #[serde(flatten)]
    pub file: ChangedFile,
    pub kind: FileKind,
    /// Conditions this file triggers, from `release_policy::CONDITIONS`.
    pub conditions: Vec<String>,
}

/// A triggered condition and the files that are its evidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConditionEvidence {
    pub condition: String,
    pub reason: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeAnalysis {
    /// Files GitHub reported in total (may exceed `files.len()`).
    pub total_files: u64,
    pub additions: u64,
    pub deletions: u64,
    pub files: Vec<ClassifiedFile>,
    pub conditions: Vec<ConditionEvidence>,
    /// Things the analysis could not settle; each one needs a person's eye.
    pub uncertainty: Vec<String>,
    /// What the push that started this run changed, for reading only. The
    /// policy always matches the whole pull request (`files`): a push can
    /// undo an earlier one, and a release ships the pull request, not a push.
    #[serde(default)]
    pub push: Option<PushChanges>,
}

/// The files one push changed: `before_sha` → the run's commit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushChanges {
    pub before_sha: String,
    /// Files GitHub reported in total (may exceed `files.len()`).
    pub total_files: u64,
    pub files: Vec<ChangedFile>,
    /// The push rewrote history (a force push), so the comparison runs from
    /// the commits' common ancestor rather than from `before_sha` itself.
    pub rewrote_history: bool,
}

const DEPENDENCY_MANIFESTS: &[&str] = &[
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "cargo.toml",
    "cargo.lock",
    "go.mod",
    "go.sum",
    "requirements.txt",
    "pyproject.toml",
    "poetry.lock",
    "pipfile",
    "pipfile.lock",
    "uv.lock",
    "gemfile",
    "gemfile.lock",
    "composer.json",
    "composer.lock",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
];

fn segments(path: &str) -> impl Iterator<Item = String> + '_ {
    path.split('/').map(str::to_ascii_lowercase)
}

fn is_dependency_manifest(path: &str) -> bool {
    let name = segments(path).last().unwrap_or_default();
    DEPENDENCY_MANIFESTS.contains(&name.as_str())
        || (name.starts_with("requirements") && name.ends_with(".txt"))
}

fn is_schema_change(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let in_dir = |dir: &str| segments(path).any(|s| s == dir);
    in_dir("migrations")
        || in_dir("migrate")
        || lower.contains("alembic/versions/")
        || lower.ends_with(".sql")
        || lower.ends_with("schema.prisma")
        || lower.ends_with("db/schema.rb")
        || lower.ends_with("structure.sql")
}

fn is_checkout_api(path: &str) -> bool {
    segments(path).any(|s| s.contains("checkout"))
}

fn kind_of(path: &str) -> FileKind {
    let lower = path.to_ascii_lowercase();
    let name = segments(path).last().unwrap_or_default();
    if is_schema_change(path) {
        FileKind::Migration
    } else if is_dependency_manifest(path) {
        FileKind::Dependency
    } else if lower.starts_with(".github/workflows/") {
        FileKind::Workflow
    } else if segments(path)
        .any(|s| matches!(s.as_str(), "test" | "tests" | "__tests__" | "spec" | "e2e"))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.ends_with("_test.go")
        || name.ends_with("_test.rs")
    {
        FileKind::Test
    } else if name.ends_with(".md")
        || name.ends_with(".mdx")
        || segments(path).next().as_deref() == Some("docs")
    {
        FileKind::Docs
    } else {
        FileKind::Source
    }
}

fn conditions_of(path: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    if is_schema_change(path) {
        found.push("database_schema_changed");
    }
    // Tests about checkout don't change the checkout API.
    if is_checkout_api(path) && kind_of(path) != FileKind::Test && kind_of(path) != FileKind::Docs {
        found.push("checkout_api_changed");
    }
    if is_dependency_manifest(path) {
        found.push("dependency_manifest_changed");
    }
    found
}

fn reason(condition: &str) -> &'static str {
    match condition {
        "database_schema_changed" => "Migration, SQL or schema files changed.",
        "checkout_api_changed" => "Files under a checkout path changed.",
        "dependency_manifest_changed" => "A dependency manifest or lockfile changed.",
        _ => "",
    }
}

/// Classifies `files` (the first `MAX_FILES` GitHub listed). `total_files`
/// is GitHub's count for the pull request, so a cut-off list is reported.
pub fn analyze(files: &[ChangedFile], total_files: u64) -> ChangeAnalysis {
    let mut uncertainty = Vec::new();
    let read = files.len() as u64;
    if total_files > read {
        uncertainty.push(format!(
            "Only {read} of {total_files} changed files were read. Conditions in the other {} are unknown.",
            total_files - read
        ));
    }

    let classified: Vec<ClassifiedFile> = files
        .iter()
        .map(|file| {
            let mut conditions: Vec<String> = conditions_of(&file.path)
                .into_iter()
                .map(String::from)
                .collect();
            // A rename out of a gated area still touches it.
            if let Some(previous) = &file.previous_path {
                for condition in conditions_of(previous) {
                    if !conditions.iter().any(|c| c == condition) {
                        conditions.push(condition.into());
                    }
                }
            }
            ClassifiedFile {
                kind: kind_of(&file.path),
                conditions,
                file: file.clone(),
            }
        })
        .collect();

    let workflows: Vec<&str> = classified
        .iter()
        .filter(|f| f.kind == FileKind::Workflow)
        .map(|f| f.file.path.as_str())
        .collect();
    if !workflows.is_empty() {
        uncertainty.push(format!(
            "Workflow files changed ({}). Checks from these workflows run the changed definitions, so review them before trusting their results.",
            workflows.join(", ")
        ));
    }
    if classified
        .iter()
        .any(|f| f.kind == FileKind::Migration && f.file.status == "removed")
    {
        uncertainty.push("A migration was deleted. Environments that already applied it may no longer match the schema.".into());
    }
    let binary = classified
        .iter()
        .filter(|f| f.file.additions == 0 && f.file.deletions == 0 && f.file.status == "modified")
        .count();
    if binary > 0 {
        uncertainty.push(format!(
            "{binary} modified file{} had no line changes (binary or mode-only); their contents weren't compared.",
            if binary == 1 { "" } else { "s" }
        ));
    }

    let conditions = crate::release_policy::CONDITIONS
        .iter()
        .filter_map(|condition| {
            let files: Vec<String> = classified
                .iter()
                .filter(|f| f.conditions.iter().any(|c| c == condition))
                .map(|f| f.file.path.clone())
                .collect();
            (!files.is_empty()).then(|| ConditionEvidence {
                condition: (*condition).into(),
                reason: reason(condition).into(),
                files,
            })
        })
        .collect();

    ChangeAnalysis {
        total_files: total_files.max(read),
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        files: classified,
        conditions,
        uncertainty,
        push: None,
    }
}

impl ChangeAnalysis {
    /// Conditions the plan must honor. When some files weren't read, every
    /// condition applies: an unseen file could trigger any of them.
    pub fn triggered(&self) -> Vec<String> {
        if self.total_files > self.files.len() as u64 {
            return crate::release_policy::CONDITIONS
                .iter()
                .map(|c| (*c).to_string())
                .collect();
        }
        self.conditions
            .iter()
            .map(|c| c.condition.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, status: &str) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            status: status.into(),
            additions: 3,
            deletions: 1,
            previous_path: None,
        }
    }

    fn triggered(analysis: &ChangeAnalysis) -> Vec<(&str, Vec<&str>)> {
        analysis
            .conditions
            .iter()
            .map(|c| {
                (
                    c.condition.as_str(),
                    c.files.iter().map(String::as_str).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn every_condition_names_its_files() {
        let files = [
            file("db/migrations/0004_add_orders.sql", "added"),
            file("src/api/checkout/handler.ts", "modified"),
            file("src/api/checkout/handler.test.ts", "modified"),
            file("apps/web/package.json", "modified"),
            file("README.md", "modified"),
        ];
        let analysis = analyze(&files, 5);
        assert_eq!(
            triggered(&analysis),
            vec![
                (
                    "database_schema_changed",
                    vec!["db/migrations/0004_add_orders.sql"]
                ),
                ("checkout_api_changed", vec!["src/api/checkout/handler.ts"]),
                ("dependency_manifest_changed", vec!["apps/web/package.json"]),
            ]
        );
        assert_eq!(
            (analysis.additions, analysis.deletions, analysis.total_files),
            (15, 5, 5)
        );
        let kinds: Vec<FileKind> = analysis.files.iter().map(|f| f.kind).collect();
        use FileKind::*;
        assert_eq!(kinds, vec![Migration, Source, Test, Dependency, Docs]);
        assert!(analysis.uncertainty.is_empty());
        // Every condition the classifier names is one the policy accepts.
        for c in &analysis.conditions {
            assert!(crate::release_policy::CONDITIONS.contains(&c.condition.as_str()));
        }
    }

    #[test]
    fn a_plain_change_triggers_nothing() {
        let analysis = analyze(&[file("src/lib/format.ts", "modified")], 1);
        assert!(analysis.conditions.is_empty() && analysis.uncertainty.is_empty());
    }

    #[test]
    fn what_was_not_seen_is_reported() {
        let mut renamed = file("src/payments/handler.ts", "renamed");
        renamed.previous_path = Some("src/checkout/handler.ts".into());
        let mut binary = file("public/logo.png", "modified");
        (binary.additions, binary.deletions) = (0, 0);
        let files = [
            renamed,
            binary,
            file(".github/workflows/stackspan-ci.yml", "modified"),
            file("migrations/0002.sql", "removed"),
        ];
        let analysis = analyze(&files, 450);
        assert_eq!(
            triggered(&analysis),
            vec![
                ("database_schema_changed", vec!["migrations/0002.sql"]),
                ("checkout_api_changed", vec!["src/payments/handler.ts"]),
            ]
        );
        let text = analysis.uncertainty.join(" | ");
        assert!(text.contains("Only 4 of 450"), "{text}");
        // Unread files could trigger anything, so every condition applies.
        assert_eq!(
            analysis.triggered().len(),
            crate::release_policy::CONDITIONS.len()
        );
        assert!(
            text.contains(".github/workflows/stackspan-ci.yml"),
            "{text}"
        );
        assert!(text.contains("migration was deleted"), "{text}");
        assert!(
            text.contains("1 modified file had no line changes"),
            "{text}"
        );
    }
}
