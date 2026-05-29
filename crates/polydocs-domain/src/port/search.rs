use async_trait::async_trait;

use crate::{
    BlameEntry, CommitSha, DocsPath, Document, DocumentIdentifier, Embedding, Library,
    LibraryIdentifier,
};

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

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError>;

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
