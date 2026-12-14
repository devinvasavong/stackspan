use serde::Serialize;

use crate::{Installation, Repository, RepositorySelection};

/// Whether an installation is scoped the way FR-01 requires: exactly one
/// explicitly selected repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RepositoryScope {
    /// Ready to register.
    Single { repository: Repository },
    /// "All repositories" was chosen. Too broad, even if only one exists today.
    AllRepositories { manage_url: String },
    /// Several repositories were selected; the user must narrow it to one.
    Multiple {
        repositories: Vec<Repository>,
        manage_url: String,
    },
    /// No repository was selected.
    Empty { manage_url: String },
}

impl RepositoryScope {
    pub fn from_repositories(
        installation: &Installation,
        mut repositories: Vec<Repository>,
    ) -> Self {
        let manage_url = installation.html_url.clone();
        if installation.repository_selection == RepositorySelection::All {
            return Self::AllRepositories { manage_url };
        }
        match repositories.len() {
            0 => Self::Empty { manage_url },
            1 => Self::Single {
                repository: repositories.remove(0),
            },
            _ => Self::Multiple {
                repositories,
                manage_url,
            },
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
    fn one_selected_repository_is_ready() {
        let scope = RepositoryScope::from_repositories(
            &installation(RepositorySelection::Selected),
            vec![repo("shop")],
        );
        assert_eq!(
            scope,
            RepositoryScope::Single {
                repository: repo("shop")
            }
        );
    }

    #[test]
    fn all_repositories_is_rejected_even_with_one_repo() {
        let scope = RepositoryScope::from_repositories(
            &installation(RepositorySelection::All),
            vec![repo("shop")],
        );
        assert!(matches!(scope, RepositoryScope::AllRepositories { .. }));
    }

    #[test]
    fn several_or_zero_repositories_need_changes() {
        let selected = installation(RepositorySelection::Selected);
        let many = RepositoryScope::from_repositories(&selected, vec![repo("a"), repo("b")]);
        assert!(
            matches!(many, RepositoryScope::Multiple { ref repositories, .. } if repositories.len() == 2)
        );
        let none = RepositoryScope::from_repositories(&selected, vec![]);
        assert!(matches!(none, RepositoryScope::Empty { .. }));
    }
}
