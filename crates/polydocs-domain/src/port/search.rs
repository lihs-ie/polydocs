use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::{
    BlameEntry, CommitSha, DocsPath, Document, DocumentIdentifier, Embedding, Library,
    LibraryIdentifier,
};

mod metrics_summary;

pub use metrics_summary::MetricsSummary;

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait VectorStore: Send + Sync {
    async fn upsert(
        &self,
        document: DocumentIdentifier,
        embedding: &Embedding,
    ) -> Result<(), VectorStoreError>;

    async fn search<'a>(
        &self,
        query: &Embedding,
        library: Option<&'a LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, VectorStoreError>;

    async fn delete(&self, document: DocumentIdentifier) -> Result<(), VectorStoreError>;

    async fn delete_by_library(&self, library: &LibraryIdentifier) -> Result<(), VectorStoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum VectorStoreError {
    #[error("sqlite-vec error: {0}")]
    Backend(String),
    #[error("dimension mismatch: expected {expected}, got {actual}")]
    DimensionMismatch { expected: usize, actual: usize },
    #[error("vector store unavailable (degraded to FTS5-only mode)")]
    Unavailable,
}

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait DocStore: Send + Sync {
    async fn upsert_document(
        &self,
        document: &Document,
    ) -> Result<DocumentIdentifier, DocStoreError>;

    async fn fts5_search<'a>(
        &self,
        query: &str,
        library: Option<&'a LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, DocStoreError>;

    async fn fetch_documents(
        &self,
        documents: &[DocumentIdentifier],
    ) -> Result<Vec<Document>, DocStoreError>;

    /// Resolves the `uq_documents_chunk UNIQUE (library, path, chunk_index)`
    /// logical key to the numeric [`DocumentIdentifier`].
    ///
    /// Returns `Ok(None)` when no chunk exists for the given coordinates
    /// (this is the absence-of-row case, not an error). The `uq_documents_chunk`
    /// uniqueness constraint guarantees at most one matching row, so this is an
    /// index seek that backs the MCP `read` tool's `(library, path[, chunk_index])`
    /// selector.
    async fn get_document_by_coords(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        chunk_index: u32,
    ) -> Result<Option<DocumentIdentifier>, DocStoreError>;

    async fn delete_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError>;

    async fn get_library(
        &self,
        identifier: &LibraryIdentifier,
    ) -> Result<Option<Library>, DocStoreError>;

    async fn upsert_library(&self, library: &Library) -> Result<(), DocStoreError>;

    /// Persists a remote freshness check (`commits_behind` / `origin_head_sha` /
    /// `checked_at`) without touching `last_synced_sha` or re-indexing, so the
    /// read paths surface honest `is_latest` while staying offline.
    async fn update_library_freshness(
        &self,
        identifier: &LibraryIdentifier,
        commits_behind: u64,
        origin_head_sha: &CommitSha,
        checked_at: DateTime<Utc>,
    ) -> Result<(), DocStoreError>;

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError>;

    /// Returns up to `n` indexed library identifiers whose names are the
    /// closest fuzzy matches for `name`, ordered best-match first.
    ///
    /// Used to power "did you mean: X, Y, Z?" suggestions when a search by an
    /// exact library identifier finds nothing. The similarity metric and
    /// threshold live in the implementation (infrastructure layer); the domain
    /// only owns the contract. Returns an empty `Vec` when nothing is similar
    /// enough to suggest (not an error).
    async fn nearest_library(
        &self,
        name: &str,
        n: usize,
    ) -> Result<Vec<LibraryIdentifier>, DocStoreError>;

    async fn delete_library(&self, identifier: &LibraryIdentifier) -> Result<(), DocStoreError>;

    async fn get_blame_entry(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        sha: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError>;

    async fn upsert_blame_entry(&self, entry: &BlameEntry) -> Result<(), DocStoreError>;

    async fn gc_blame_cache(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        latest_sha: &CommitSha,
    ) -> Result<u64, DocStoreError>;

    /// Removes all `blame_cache` rows for a file that has been deleted from
    /// the repository. Called when a path appears in `deleted_paths` during
    /// incremental sync to prevent indefinite accumulation of orphaned rows.
    async fn delete_blame_cache_for_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError>;

    /// Returns the total number of document chunks stored for a given library.
    ///
    /// Returns `0` when the library has no indexed documents (not an error).
    async fn count_documents_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<u64, DocStoreError>;

    /// Returns the distinct `DocsPath` values (file-level paths) of all
    /// document chunks stored for a given library.
    ///
    /// Each path appears at most once regardless of how many chunk_index rows
    /// it has. Returns an empty `Vec` when the library has no indexed documents.
    async fn list_document_paths_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<Vec<DocsPath>, DocStoreError>;

    /// Returns the total number of document chunks for a given file path within
    /// a library.
    ///
    /// Returns `0` when no chunks are stored for that path (not an error).
    /// Used to populate `chunk_count` in the MCP `read` tool response so that
    /// callers know whether to request additional chunks.
    async fn count_chunks_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<u64, DocStoreError>;

    /// Queries `metrics_events` and returns aggregate statistics for the
    /// most recent `window_hours` hours.  Returns a zeroed `MetricsSummary`
    /// when no events are found.
    async fn get_metrics_summary(&self, window_hours: u32)
    -> Result<MetricsSummary, DocStoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum DocStoreError {
    #[error("rusqlite error: {0}")]
    Sqlite(String),
    #[error("not found: library={library}")]
    NotFound { library: String },
    #[error("constraint violation: {0}")]
    Constraint(String),
    #[error("fts5 syntax error: {query}")]
    Fts5SyntaxError { query: String },
    #[error("store unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("database corruption detected: {detail}")]
    Corruption { detail: String },
    #[error("database busy: {0}")]
    Busy(String),
}
