use std::sync::Arc;

use async_trait::async_trait;

use std::path::Path;

use crate::{
    BlameEntry, CommitSha, DocsPath, DocumentIdentifier, Embedder, EmbedderError, Embedding,
    GitClient, GitClientError, LibraryIdentifier,
};

use super::{VectorStore, VectorStoreError};

mod doc_store;

#[async_trait]
impl<T> VectorStore for Arc<T>
where
    T: VectorStore + ?Sized,
{
    async fn upsert(
        &self,
        document: DocumentIdentifier,
        embedding: &Embedding,
    ) -> Result<(), VectorStoreError> {
        self.as_ref().upsert(document, embedding).await
    }

    async fn search<'a>(
        &self,
        query: &Embedding,
        library: Option<&'a LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, VectorStoreError> {
        self.as_ref().search(query, library, limit).await
    }

    async fn delete(&self, document: DocumentIdentifier) -> Result<(), VectorStoreError> {
        self.as_ref().delete(document).await
    }

    async fn delete_by_library(&self, library: &LibraryIdentifier) -> Result<(), VectorStoreError> {
        self.as_ref().delete_by_library(library).await
    }
}

#[async_trait]
impl<T> GitClient for Arc<T>
where
    T: GitClient + ?Sized,
{
    async fn blame(
        &self,
        repo_path: &Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError> {
        self.as_ref().blame(repo_path, library, file_path).await
    }

    async fn log_commits_behind(
        &self,
        repo_path: &Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<u64, GitClientError> {
        self.as_ref()
            .log_commits_behind(repo_path, from_sha, to_sha, docs_path)
            .await
    }
}

#[async_trait]
impl<T> Embedder for Arc<T>
where
    T: Embedder + ?Sized,
{
    async fn embed(&self, text: &str) -> Result<Embedding, EmbedderError> {
        self.as_ref().embed(text).await
    }

    async fn embed_batch<'a>(&self, texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError> {
        self.as_ref().embed_batch(texts).await
    }
}
