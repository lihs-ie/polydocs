use std::path::Path;

use async_trait::async_trait;

use crate::{
    BaseUrl, Chunk, CommitSha, DocsPath, Document, Embedding, FunctionSignature, LibraryIdentifier,
    ValidationError,
};

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait Cloner: Send + Sync {
    async fn clone_sparse(
        &self,
        repo_url: &BaseUrl,
        branch: &str,
        docs_path: &DocsPath,
        dest: &Path,
    ) -> Result<CommitSha, ClonerError>;

    async fn fetch_head_sha(
        &self,
        repo_url: &BaseUrl,
        branch: &str,
    ) -> Result<CommitSha, ClonerError>;

    async fn diff_paths(
        &self,
        repo_path: &Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<Vec<DocsPath>, ClonerError>;

    async fn fetch_and_checkout(
        &self,
        repo_path: &Path,
        branch: &str,
        docs_path: &DocsPath,
        target_sha: &CommitSha,
    ) -> Result<(), ClonerError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ClonerError {
    #[error("git error: {0}")]
    Git(String),
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("repository not found: {url}")]
    NotFound { url: String },
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
    #[error("network error: {0}")]
    Network(String),
}

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait Parser: Send + Sync {
    async fn parse(&self, content: &str, path: &DocsPath) -> Result<ParsedDocument, ParserError>;

    fn supported_extension(&self) -> &str;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDocument {
    pub title: Option<String>,
    pub headings: Vec<String>,
    pub plain_text: String,
    pub code_blocks: Vec<CodeBlock>,
    /// Function/type signatures extracted from `code_blocks` by the parser
    /// (infrastructure side, via `CitationExtractor` / tree-sitter).
    ///
    /// Domain code such as `ChunkingService` must NOT re-extract these (that
    /// would require a parser dependency it is not allowed to have); it only
    /// routes the already-extracted signatures onto the chunks that contain
    /// code. Per-chunk attribution is document-granular in v1 (every code-
    /// bearing chunk receives the document's signature set) — precise per-code-
    /// block routing is a follow-up, mirroring the per-chunk line-range note in
    /// `ChunkingService`.
    pub function_signatures: Vec<FunctionSignature>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    pub language: Option<String>,
    pub content: String,
    pub line_start: u32,
    pub line_end: u32,
}

#[cfg_attr(feature = "mock", mockall::automock)]
pub trait ParserRegistry: Send + Sync {
    fn get_parser<'a>(&'a self, extension: &str) -> Option<&'a dyn Parser>;

    fn supported_extensions(&self) -> Vec<&'static str>;
}

#[derive(Debug, thiserror::Error)]
pub enum ParserError {
    #[error("subprocess failed: exit_code={code}, stderr={stderr}")]
    SubprocessFailed { code: i32, stderr: String },
    #[error("adapter not found: binary={binary}")]
    AdaptorMissing { binary: String },
    #[error("parse error: {reason}")]
    ParseFailed { reason: String },
    #[error("unsupported extension: {ext}")]
    UnsupportedExtension { ext: String },
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
}

#[cfg_attr(feature = "mock", mockall::automock)]
pub trait Chunker: Send + Sync {
    fn chunk(&self, document: &ParsedDocument, path: &DocsPath)
    -> Result<Vec<Chunk>, ChunkerError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ChunkerError {
    #[error("content validation failed: {0}")]
    Validation(#[from] ValidationError),
    #[error("chunk splitting failed: {reason}")]
    SplitFailed { reason: String },
}

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait Embedder: Send + Sync {
    async fn embed(&self, text: &str) -> Result<Embedding, EmbedderError>;

    async fn embed_batch<'a>(&self, texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError>;
}

#[derive(Debug, thiserror::Error)]
pub enum EmbedderError {
    #[error("model not found: {path}")]
    ModelNotFound { path: String },
    #[error("inference failed: {0}")]
    InferenceFailed(String),
    #[error("model download failed: {0}")]
    DownloadFailed(String),
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
    #[error("embedder unavailable (FTS5-only degraded mode active)")]
    Unavailable,
}

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait Writer: Send + Sync {
    async fn write_documents(
        &self,
        library: &LibraryIdentifier,
        documents: &[Document],
    ) -> Result<u64, WriterError>;

    async fn delete_documents_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<u64, WriterError>;
}

#[derive(Debug, thiserror::Error)]
pub enum WriterError {
    #[error("write failed: {0}")]
    Write(String),
    #[error("transaction failed: {0}")]
    Transaction(String),
}
