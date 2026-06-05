use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use polydocs_domain::{Cloner, DocStore, GitClient, Library, LibraryIdentifier};

use crate::dto::{CheckOutdatedInput, CheckOutdatedOutput, LibraryFreshnessResult};
use crate::error::CheckOutdatedUseCaseError;

/// `polydocs outdated` — explicit, user-triggered remote freshness check.
///
/// For each target library it compares the indexed `last_synced_sha` against
/// the current origin HEAD and persists the result (`commits_behind`,
/// `origin_head_sha`, `checked_at`) WITHOUT re-indexing, so the offline read
/// paths (`search` / `read` / `list_libraries`) can surface honest
/// `is_latest` / `commits_behind` afterwards.
///
/// This is the only path that touches the network for freshness: the read
/// paths never do. When `POLYDOCS_OFFLINE=1` the check refuses to run.
///
/// Counting the path-filtered commits requires the origin commits to be present
/// locally, so when the remote has advanced the local sparse clone is fast-
/// forward-fetched (no re-index) before [`GitClient::log_commits_behind`].
pub struct CheckOutdatedUseCase<ClonePort, GitClientPort, DocStorePort>
where
    ClonePort: Cloner,
    GitClientPort: GitClient,
    DocStorePort: DocStore,
{
    cloner: Arc<ClonePort>,
    git_client: Arc<GitClientPort>,
    doc_store: Arc<DocStorePort>,
    clone_root: PathBuf,
    offline: bool,
}

impl<ClonePort, GitClientPort, DocStorePort>
    CheckOutdatedUseCase<ClonePort, GitClientPort, DocStorePort>
where
    ClonePort: Cloner,
    GitClientPort: GitClient,
    DocStorePort: DocStore,
{
    pub fn new(
        cloner: Arc<ClonePort>,
        git_client: Arc<GitClientPort>,
        doc_store: Arc<DocStorePort>,
        clone_root: PathBuf,
    ) -> Self {
        let offline = std::env::var("POLYDOCS_OFFLINE").as_deref() == Ok("1");
        Self {
            cloner,
            git_client,
            doc_store,
            clone_root,
            offline,
        }
    }

    /// Override the offline flag without touching the environment (tests).
    #[cfg(test)]
    pub fn with_offline(mut self, offline: bool) -> Self {
        self.offline = offline;
        self
    }

    pub async fn execute(
        &self,
        input: CheckOutdatedInput,
    ) -> Result<CheckOutdatedOutput, CheckOutdatedUseCaseError> {
        if self.offline {
            return Err(CheckOutdatedUseCaseError::OfflineModeActive);
        }

        let libraries: Vec<Library> = match &input.library_name {
            Some(name) => {
                let identifier = LibraryIdentifier::new(name).map_err(|_| {
                    CheckOutdatedUseCaseError::LibraryNotFound { name: name.clone() }
                })?;
                let library = self
                    .doc_store
                    .get_library(&identifier)
                    .await?
                    .ok_or(CheckOutdatedUseCaseError::LibraryNotFound { name: name.clone() })?;
                vec![library]
            }
            None => self.doc_store.list_libraries().await?,
        };

        let mut results = Vec::with_capacity(libraries.len());
        for library in &libraries {
            results.push(self.check_one(library).await?);
        }

        Ok(CheckOutdatedOutput { libraries: results })
    }

    async fn check_one(
        &self,
        library: &Library,
    ) -> Result<LibraryFreshnessResult, CheckOutdatedUseCaseError> {
        let identifier = library.identifier.as_str().to_string();

        // A library that has never been synced has nothing to compare against.
        let Some(last_synced_sha) = library.last_synced_sha.clone() else {
            return Ok(LibraryFreshnessResult {
                library: identifier,
                checked: false,
                is_latest: false,
                commits_behind: 0,
                origin_head_sha: None,
                last_synced_sha: None,
            });
        };

        // Network: resolve the current origin HEAD for the tracked branch.
        let origin_head_sha = self
            .cloner
            .fetch_head_sha(&library.repo, &library.branch)
            .await?;

        let is_latest = origin_head_sha == last_synced_sha;
        let commits_behind = if is_latest {
            0
        } else {
            // Bring the origin commits into the local clone (no re-index) so the
            // path-filtered revwalk can count them.
            let repo_path = self.clone_root.join(library.identifier.as_str());
            self.cloner
                .fetch_and_checkout(
                    &repo_path,
                    &library.branch,
                    &library.docs_path,
                    &origin_head_sha,
                )
                .await?;
            self.git_client
                .log_commits_behind(
                    &repo_path,
                    &last_synced_sha,
                    &origin_head_sha,
                    &library.docs_path,
                )
                .await?
        };

        // Persist the check result without touching `last_synced_sha`.
        self.doc_store
            .update_library_freshness(
                &library.identifier,
                commits_behind,
                &origin_head_sha,
                Utc::now(),
            )
            .await?;

        Ok(LibraryFreshnessResult {
            library: identifier,
            checked: true,
            is_latest,
            commits_behind,
            origin_head_sha: Some(origin_head_sha.as_str().to_string()),
            last_synced_sha: Some(last_synced_sha.as_str().to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;
    use polydocs_domain::{
        BaseUrl, CommitSha, DocsPath, Library, LibraryIdentifier, LibraryName,
        port::{MockCloner, MockDocStore, MockGitClient},
    };

    use super::*;
    use crate::dto::CheckOutdatedInput;

    fn synced_library(name: &str, sha: &str) -> Library {
        let mut library = Library::new(
            LibraryIdentifier::new(name).unwrap(),
            LibraryName::new(name).unwrap(),
            BaseUrl::new("https://github.com/example/repo").unwrap(),
            "main".to_string(),
            DocsPath::new("docs").unwrap(),
            BaseUrl::new("https://example.com/docs").unwrap(),
        );
        library.update_synced_sha(CommitSha::new(sha).unwrap(), Utc::now());
        library
    }

    fn use_case(
        cloner: MockCloner,
        git_client: MockGitClient,
        doc_store: MockDocStore,
    ) -> CheckOutdatedUseCase<MockCloner, MockGitClient, MockDocStore> {
        CheckOutdatedUseCase::new(
            Arc::new(cloner),
            Arc::new(git_client),
            Arc::new(doc_store),
            PathBuf::from("/tmp/polydocs-test-clones"),
        )
        .with_offline(false)
    }

    #[tokio::test]
    async fn offline_mode_refuses_to_check() {
        let use_case = CheckOutdatedUseCase::new(
            Arc::new(MockCloner::new()),
            Arc::new(MockGitClient::new()),
            Arc::new(MockDocStore::new()),
            PathBuf::from("/tmp"),
        )
        .with_offline(true);

        let result = use_case
            .execute(CheckOutdatedInput {
                library_name: Some("tokio".to_string()),
            })
            .await;
        assert!(matches!(
            result,
            Err(CheckOutdatedUseCaseError::OfflineModeActive)
        ));
    }

    #[tokio::test]
    async fn reports_up_to_date_without_fetching_history() {
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_library()
            .returning(|_| Ok(Some(synced_library("tokio", "abcdef1"))));
        // Up to date → freshness persisted with commits_behind = 0.
        doc_store
            .expect_update_library_freshness()
            .withf(|_, behind, origin, _| *behind == 0 && origin.as_str() == "abcdef1")
            .returning(|_, _, _, _| Ok(()));

        let mut cloner = MockCloner::new();
        cloner
            .expect_fetch_head_sha()
            .returning(|_, _| Ok(CommitSha::new("abcdef1").unwrap()));
        // Up to date → must NOT fetch history or checkout.
        cloner.expect_fetch_and_checkout().times(0);

        let git_client = MockGitClient::new(); // log_commits_behind must not be called.

        let output = use_case(cloner, git_client, doc_store)
            .execute(CheckOutdatedInput {
                library_name: Some("tokio".to_string()),
            })
            .await
            .expect("check succeeds");

        assert_eq!(output.libraries.len(), 1);
        let result = &output.libraries[0];
        assert!(result.checked);
        assert!(result.is_latest);
        assert_eq!(result.commits_behind, 0);
    }

    #[tokio::test]
    async fn counts_commits_behind_when_remote_advanced() {
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_library()
            .returning(|_| Ok(Some(synced_library("tokio", "abcdef1"))));
        doc_store
            .expect_update_library_freshness()
            .withf(|_, behind, origin, _| *behind == 3 && origin.as_str() == "fedcba2")
            .returning(|_, _, _, _| Ok(()));

        let mut cloner = MockCloner::new();
        cloner
            .expect_fetch_head_sha()
            .returning(|_, _| Ok(CommitSha::new("fedcba2").unwrap()));
        cloner
            .expect_fetch_and_checkout()
            .times(1)
            .returning(|_, _, _, _| Ok(()));

        let mut git_client = MockGitClient::new();
        git_client
            .expect_log_commits_behind()
            .withf(|_, from, to, _| from.as_str() == "abcdef1" && to.as_str() == "fedcba2")
            .returning(|_, _, _, _| Ok(3));

        let output = use_case(cloner, git_client, doc_store)
            .execute(CheckOutdatedInput {
                library_name: Some("tokio".to_string()),
            })
            .await
            .expect("check succeeds");

        let result = &output.libraries[0];
        assert!(result.checked);
        assert!(!result.is_latest);
        assert_eq!(result.commits_behind, 3);
        assert_eq!(result.origin_head_sha.as_deref(), Some("fedcba2"));
    }

    #[tokio::test]
    async fn never_synced_library_is_reported_unchecked() {
        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| {
            Ok(Some(Library::new(
                LibraryIdentifier::new("tokio").unwrap(),
                LibraryName::new("tokio").unwrap(),
                BaseUrl::new("https://github.com/example/repo").unwrap(),
                "main".to_string(),
                DocsPath::new("docs").unwrap(),
                BaseUrl::new("https://example.com/docs").unwrap(),
            )))
        });
        // No network and no persistence for a never-synced library.

        let mut cloner = MockCloner::new();
        cloner.expect_fetch_head_sha().times(0);
        let git_client = MockGitClient::new();

        let output = use_case(cloner, git_client, doc_store)
            .execute(CheckOutdatedInput {
                library_name: Some("tokio".to_string()),
            })
            .await
            .expect("check succeeds");

        let result = &output.libraries[0];
        assert!(!result.checked);
        assert_eq!(result.commits_behind, 0);
        assert_eq!(result.last_synced_sha, None);
    }

    #[tokio::test]
    async fn unknown_library_name_is_not_found() {
        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));

        let result = use_case(MockCloner::new(), MockGitClient::new(), doc_store)
            .execute(CheckOutdatedInput {
                library_name: Some("nextjs".to_string()),
            })
            .await;
        assert!(matches!(
            result,
            Err(CheckOutdatedUseCaseError::LibraryNotFound { .. })
        ));
    }
}
