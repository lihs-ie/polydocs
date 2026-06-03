use std::sync::Arc;

use async_trait::async_trait;

use std::path::Path;

use crate::{
    BlameEntry, CommitSha, DocsPath, Document, DocumentIdentifier, Embedder, EmbedderError,
    Embedding, GitClient, GitClientError, Library, LibraryIdentifier,
};

use super::{DocStore, DocStoreError, MetricsSummary, VectorStore, VectorStoreError};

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
impl<T> DocStore for Arc<T>
where
    T: DocStore + ?Sized,
{
    async fn upsert_document(
        &self,
        document: &Document,
    ) -> Result<DocumentIdentifier, DocStoreError> {
        self.as_ref().upsert_document(document).await
    }

    async fn fts5_search<'a>(
        &self,
        query: &str,
        library: Option<&'a LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, DocStoreError> {
        self.as_ref().fts5_search(query, library, limit).await
    }

    async fn fetch_documents(
        &self,
        documents: &[DocumentIdentifier],
    ) -> Result<Vec<Document>, DocStoreError> {
        self.as_ref().fetch_documents(documents).await
    }

    async fn get_document_by_coords(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        chunk_index: u32,
    ) -> Result<Option<DocumentIdentifier>, DocStoreError> {
        self.as_ref()
            .get_document_by_coords(library, path, chunk_index)
            .await
    }

    async fn delete_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError> {
        self.as_ref().delete_by_path(library, path).await
    }

    async fn get_library(
        &self,
        identifier: &LibraryIdentifier,
    ) -> Result<Option<Library>, DocStoreError> {
        self.as_ref().get_library(identifier).await
    }

    async fn upsert_library(&self, library: &Library) -> Result<(), DocStoreError> {
        self.as_ref().upsert_library(library).await
    }

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError> {
        self.as_ref().list_libraries().await
    }

    async fn delete_library(&self, identifier: &LibraryIdentifier) -> Result<(), DocStoreError> {
        self.as_ref().delete_library(identifier).await
    }

    async fn get_blame_entry(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        sha: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError> {
        self.as_ref().get_blame_entry(library, path, sha).await
    }

    async fn upsert_blame_entry(&self, entry: &BlameEntry) -> Result<(), DocStoreError> {
        self.as_ref().upsert_blame_entry(entry).await
    }

    async fn gc_blame_cache(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        latest_sha: &CommitSha,
    ) -> Result<u64, DocStoreError> {
        self.as_ref()
            .gc_blame_cache(library, path, latest_sha)
            .await
    }

    async fn count_documents_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<u64, DocStoreError> {
        self.as_ref().count_documents_by_library(library).await
    }

    async fn get_metrics_summary(
        &self,
        window_hours: u32,
    ) -> Result<MetricsSummary, DocStoreError> {
        self.as_ref().get_metrics_summary(window_hours).await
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
