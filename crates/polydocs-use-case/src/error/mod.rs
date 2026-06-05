use polydocs_domain::port::{
    ClonerError, DocStoreError, GitClientError, ParserError, PresetError, UnitOfWorkError,
    WriterError,
};
use polydocs_domain::service::HybridSearchError;

/// DD-101 SearchUseCase (UC-001).
///
/// `EmbeddingUnavailable` is **not** a fatal error — the caller receives a
/// degraded (FTS5-only) result with exit-code 0.  `Fts5SyntaxError` is handled
/// internally by tokenizing the query and retrying; it surfaces here only when
/// the retry itself fails.
#[derive(Debug, thiserror::Error)]
pub enum SearchUseCaseError {
    #[error("library not found: {name}")]
    LibraryNotFound {
        name: String,
        /// Closest fuzzy-matched indexed library identifiers, best-match first.
        /// Empty when nothing is similar enough to suggest.
        suggestions: Vec<String>,
    },

    #[error("search failed: {0}")]
    Search(#[from] HybridSearchError),

    /// Embedder unavailable — results were obtained via FTS5-only mode.
    /// This variant maps to CLI exit-code 0 (warn) per §9.2.
    #[error("embedding unavailable — running in FTS5-only mode")]
    EmbeddingUnavailable,

    /// FTS5 syntax error survived automatic tokenize-and-retry.
    #[error("query syntax error (auto-tokenized and retried)")]
    Fts5SyntaxError,

    #[error("db error: {0}")]
    Store(DocStoreError),
}

/// DD-102 AddLibraryUseCase / DD-103 AddLibraryManualUseCase (shared error enum).
#[derive(Debug, thiserror::Error)]
pub enum AddLibraryUseCaseError {
    #[error("preset not found: {name}")]
    PresetNotFound {
        name: String,
        /// Closest fuzzy-matched preset identifiers, best-match first.
        /// Empty when nothing is similar enough to suggest.
        suggestions: Vec<String>,
    },

    #[error("library already exists: {identifier}")]
    AlreadyExists { identifier: String },

    #[error("clone failed: {0}")]
    Clone(#[from] ClonerError),

    #[error("parse failed: {0}")]
    Parse(#[from] ParserError),

    #[error("write failed: {0}")]
    Write(#[from] WriterError),

    /// Returned when the repository origin is not in the allowlist and the
    /// caller must obtain user approval before proceeding.
    #[error("unknown origin — user approval required: {url}")]
    UntrustedOrigin { url: String },

    #[error("validation failed: {reason}")]
    Validation { reason: String },

    #[error("transaction failed: {0}")]
    Transaction(#[from] UnitOfWorkError),
}

/// DD-105 SyncLibraryUseCase (UC-005).
#[derive(Debug, thiserror::Error)]
pub enum SyncLibraryUseCaseError {
    #[error("library not found: {name}")]
    NotFound { name: String },

    #[error("network error: {0}")]
    Network(#[from] ClonerError),

    #[error("parse failed: {0}")]
    Parse(#[from] ParserError),

    #[error("write failed: {0}")]
    Write(#[from] WriterError),

    #[error("transaction failed: {0}")]
    Transaction(#[from] UnitOfWorkError),

    #[error("store error: {0}")]
    Store(#[from] DocStoreError),

    /// Returned when `POLYDOCS_OFFLINE=1` is set in the environment.
    #[error("offline mode: sync requires network access")]
    OfflineModeActive,

    #[error("validation failed: {reason}")]
    Validation { reason: String },
}

/// DD-104 ListLibrariesUseCase (UC-004 / UC-010).
#[derive(Debug, thiserror::Error)]
pub enum ListLibrariesUseCaseError {
    #[error("db error: {0}")]
    Store(#[from] DocStoreError),
}

/// DD-106 SetupEditorUseCase (UC-004 MCP 設定生成).
///
/// UnitOfWork is not required — only filesystem operations are performed.
#[derive(Debug, thiserror::Error)]
pub enum SetupEditorUseCaseError {
    #[error("unsupported editor: {editor}")]
    UnsupportedEditor { editor: String },

    #[error("config file not writable: {path}")]
    ConfigNotWritable { path: String },

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// DD-107 GetMetricsUseCase (UC-007 / UC-010).
#[derive(Debug, thiserror::Error)]
pub enum GetMetricsUseCaseError {
    #[error("db error: {0}")]
    Store(#[from] DocStoreError),

    /// Returned when `--format prometheus` is passed in v1.
    /// See TODO-045 for the Prometheus implementation.
    #[error("Prometheus format not implemented in v1, see TODO-045")]
    PrometheusNotImplemented,
}

/// DD-108 ValidatePresetsUseCase (UC-008).
#[derive(Debug, thiserror::Error)]
pub enum ValidatePresetsUseCaseError {
    #[error("preset registry load failed: {0}")]
    RegistryLoad(#[from] PresetError),

    #[error("network error during validation: {0}")]
    Network(String),
}

/// DD-109 EvalRetrievalUseCase (UC-007 eval / UC-009 offline).
#[derive(Debug, thiserror::Error)]
pub enum EvalRetrievalUseCaseError {
    #[error("library not found: {name}")]
    LibraryNotFound { name: String },

    #[error("questions file not found: {path}")]
    QuestionsNotFound { path: String },

    #[error("search failed: {0}")]
    Search(#[from] SearchUseCaseError),

    #[error("db error: {0}")]
    Store(#[from] DocStoreError),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// `polydocs outdated` — remote freshness check (compares origin HEAD against
/// the indexed `last_synced_sha`). Network-bound; refuses to run offline.
#[derive(Debug, thiserror::Error)]
pub enum CheckOutdatedUseCaseError {
    #[error("library not found: {name}")]
    LibraryNotFound { name: String },

    #[error("offline mode: checking remote freshness requires network access")]
    OfflineModeActive,

    #[error("network error: {0}")]
    Network(#[from] ClonerError),

    #[error("git error: {0}")]
    Git(#[from] GitClientError),

    #[error("store error: {0}")]
    Store(#[from] DocStoreError),
}

/// DD-110 ManageTrustUseCase (UC-003 / REQ-011).
///
/// UnitOfWork is not required — only `~/.polydocs/allowlist.yaml` FS operations.
#[derive(Debug, thiserror::Error)]
pub enum ManageTrustUseCaseError {
    #[error("invalid origin URL: {url}")]
    InvalidUrl { url: String },

    #[error("origin not in allowlist: {url}")]
    NotInAllowlist { url: String },

    #[error("allowlist file error: {0}")]
    FileError(#[from] std::io::Error),

    #[error("yaml parse error: {0}")]
    YamlParse(String),
}

/// DD-111 ReadDocumentUseCase (UC-001 / UC-004 MCP `read` tool).
#[derive(Debug, thiserror::Error)]
pub enum ReadDocumentUseCaseError {
    #[error("document not found: doc_id={doc_id:?}")]
    NotFound { doc_id: Option<i64> },

    #[error("library not found: {name}")]
    LibraryNotFound {
        name: String,
        /// Closest fuzzy-matched indexed library identifiers, best-match first.
        /// Empty when nothing is similar enough to suggest.
        suggestions: Vec<String>,
    },

    #[error("db error: {0}")]
    Store(#[from] DocStoreError),

    #[error("invalid input: {reason}")]
    InvalidInput { reason: String },
}
