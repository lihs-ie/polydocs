use std::path::Path;

use async_trait::async_trait;
use polydocs_domain::{
    BlameEntry, CommitSha, DocsPath, Document, GitClient, GitClientError, LibraryIdentifier,
    Writer, WriterError,
};

struct FakeWriter;

#[async_trait]
impl Writer for FakeWriter {
    async fn write_documents(
        &self,
        _library: &LibraryIdentifier,
        documents: &[Document],
    ) -> Result<u64, WriterError> {
        Ok(documents.len() as u64)
    }

    async fn delete_documents_by_path(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
    ) -> Result<u64, WriterError> {
        Ok(0)
    }
}

struct FakeGitClient;

#[async_trait]
impl GitClient for FakeGitClient {
    async fn blame(
        &self,
        _repo_path: &Path,
        _library: &LibraryIdentifier,
        _file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError> {
        Err(GitClientError::NotFound)
    }

    async fn log_commits_behind(
        &self,
        _repo_path: &Path,
        _from_sha: &CommitSha,
        _to_sha: &CommitSha,
        _docs_path: &DocsPath,
    ) -> Result<u64, GitClientError> {
        Ok(0)
    }
}

#[tokio::test]
async fn writer_and_git_ports_are_implementable() {
    let library = LibraryIdentifier::new("rust-book").unwrap();
    let path = DocsPath::new("src/doc.md").unwrap();
    let sha = CommitSha::new("abcdef1").unwrap();

    assert_eq!(
        FakeWriter
            .delete_documents_by_path(&library, &path)
            .await
            .unwrap(),
        0
    );
    assert!(matches!(
        FakeGitClient
            .blame(Path::new("/tmp/repo"), &library, &path)
            .await,
        Err(GitClientError::NotFound)
    ));
    assert_eq!(
        FakeGitClient
            .log_commits_behind(Path::new("/tmp/repo"), &sha, &sha, &path)
            .await
            .unwrap(),
        0
    );
}
