use serde::Serialize;

use crate::{Installation, Repository, RepositorySelection};

/// Whether an installation is scoped the way FR-01 requires: repositories chosen
/// one by one. Each Stackspan session then works on exactly one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RepositoryScope {
    /// One or more repositories, each chosen on GitHub.
    Selected { repositories: Vec<Repository> },
    /// "All repositories" was chosen. Too broad, even if only one exists today.
    AllRepositories,
    /// No repository was selected, or none the user can access.
    Empty,
}

impl RepositoryScope {
    pub fn from_repositories(installation: &Installation, repositories: Vec<Repository>) -> Self {
        if installation.repository_selection == RepositorySelection::All {
            Self::AllRepositories
        } else if repositories.is_empty() {
            Self::Empty
        } else {
            Self::Selected { repositories }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Account;

    fn installation(selection: RepositorySelection) -> Installation {
        Installation {
            id: 1,
            account: Account {
                login: "octo".into(),
                kind: "User".into(),
            },
            repository_selection: selection,
            html_url: "https://github.com/settings/installations/1".into(),
        }
    }

    fn repo(name: &str) -> Repository {
        Repository {
            id: 7,
            full_name: format!("octo/{name}"),
            private: true,
            default_branch: "main".into(),
            html_url: format!("https://github.com/octo/{name}"),
        }
    }

    #[test]
    fn only_repositories_chosen_one_by_one_are_accepted() {
        use RepositorySelection::{All, Selected};
        let scope = |selection, repositories| {
            RepositoryScope::from_repositories(&installation(selection), repositories)
        };
        let chosen = vec![repo("shop"), repo("docs")];
        assert_eq!(
            scope(Selected, chosen.clone()),
            RepositoryScope::Selected {
                repositories: chosen
            }
        );
        assert_eq!(scope(Selected, vec![]), RepositoryScope::Empty);
        // Even if only one exists today.
        assert_eq!(
            scope(All, vec![repo("shop")]),
            RepositoryScope::AllRepositories
        );
    }
}
