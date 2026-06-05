use std::sync::Arc;

use async_trait::async_trait;

use crate::{
    BlameEntry, CommitSha, DocsPath, Document, DocumentIdentifier, Library, LibraryIdentifier,
};

use super::super::{DocStore, DocStoreError, MetricsSummary};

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

    async fn update_library_freshness(
        &self,
        identifier: &LibraryIdentifier,
        commits_behind: u64,
        origin_head_sha: &CommitSha,
        checked_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), DocStoreError> {
        self.as_ref()
            .update_library_freshness(identifier, commits_behind, origin_head_sha, checked_at)
            .await
    }

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError> {
        self.as_ref().list_libraries().await
    }

    async fn nearest_library(
        &self,
        name: &str,
        n: usize,
    ) -> Result<Vec<LibraryIdentifier>, DocStoreError> {
        self.as_ref().nearest_library(name, n).await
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

    async fn delete_blame_cache_for_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError> {
        self.as_ref()
            .delete_blame_cache_for_path(library, path)
            .await
    }

    async fn count_documents_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<u64, DocStoreError> {
        self.as_ref().count_documents_by_library(library).await
    }

    async fn list_document_paths_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<Vec<DocsPath>, DocStoreError> {
        self.as_ref().list_document_paths_by_library(library).await
    }

    async fn count_chunks_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<u64, DocStoreError> {
        self.as_ref().count_chunks_by_path(library, path).await
    }

    async fn get_metrics_summary(
        &self,
        window_hours: u32,
    ) -> Result<MetricsSummary, DocStoreError> {
        self.as_ref().get_metrics_summary(window_hours).await
    }
}
