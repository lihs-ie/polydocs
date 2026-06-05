use std::path::Path;

use async_trait::async_trait;

use crate::{BlameEntry, CommitSha, DocsPath, LibraryIdentifier};

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait GitClient: Send + Sync {
    async fn blame(
        &self,
        repo_path: &Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError>;

    async fn log_commits_behind(
        &self,
        repo_path: &Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<u64, GitClientError>;
}

#[derive(Debug, thiserror::Error)]
pub enum GitClientError {
    #[error("git operation failed: {0}")]
    Operation(String),
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("not found")]
    NotFound,
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
}
