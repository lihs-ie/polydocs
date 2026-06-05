/// Composition root for polydocs.
///
/// Constructs all concrete Infrastructure implementations and wires them into
/// Use Case workflows via Domain trait objects (ADR-001 DIP, §9.5).
///
/// `Arc<dyn Trait>` objects are built here and injected into Use Cases.
/// Neither the Domain nor the Use Case layers see any concrete type names from
/// the Infrastructure crate.
use std::{path::PathBuf, sync::Arc};

use async_trait::async_trait;
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use polydocs_domain::{Embedder, GitClient, RrfParameters};
use polydocs_infrastructure::{
    dal::{SqliteDocStore, SqliteUnitOfWork, SqliteVecStore},
    embed::{CandleEmbedder, NullEmbedder, mini_lm_model_directory},
    git::{Git2Cloner, Git2GitClient},
    parsers::DefaultParserRegistry,
};
use polydocs_use_case::{
    AddLibraryManualUseCase, AddLibraryUseCase, CheckOutdatedUseCase, EvalRetrievalUseCase,
    GetMetricsUseCase, ListLibrariesUseCase, ReadDocumentUseCase, SearchUseCase,
    SyncLibraryUseCase, YamlPresetRegistry,
    dto::{ListLibrariesInput, ReadDocumentInput, SearchInput, SearchModeDto},
    error::{ListLibrariesUseCaseError, ReadDocumentUseCaseError, SearchUseCaseError},
};

use crate::config::PolydocsConfig;
use crate::mcp::{
    error::McpErrorKind,
    format::render_chunk_content,
    server::{BackendFailure, McpBackend},
};

/// Resolves the default directory under which sparse-checkout clones are stored.
///
/// Uses `$XDG_CACHE_HOME/polydocs/repos` with fallback to
/// `~/.cache/polydocs/repos`.
pub fn resolve_clone_root() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("polydocs")
        .join("repos")
}

/// Resolves the default presets directory bundled with the binary.
///
/// Looks for `$POLYDOCS_PRESETS_DIR` first, then falls back to
/// `$XDG_DATA_HOME/polydocs/presets` and `~/.local/share/polydocs/presets`.
/// When none of those exist the caller falls back to an empty registry.
pub fn resolve_presets_dir() -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("POLYDOCS_PRESETS_DIR") {
        let path = PathBuf::from(env_path);
        if path.exists() {
            return Some(path);
        }
    }

    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        });

    if let Some(data) = data_home {
        let candidate = data.join("polydocs").join("presets");
        if candidate.exists() {
            return Some(candidate);
        }
    }

    None
}

/// Returns `true` when the embedding model files are already cached in
/// `model_directory`, meaning [`CandleEmbedder::with_download`] will load them
/// from disk without downloading anything.
///
/// The file names mirror the HuggingFace artifacts the infrastructure
/// downloader writes (`model.safetensors` + `tokenizer.json`). This is only a
/// best-effort hint for the "Downloading embedding model…" notice; the
/// downloader remains the source of truth for whether a download actually runs.
fn model_files_present(model_directory: &std::path::Path) -> bool {
    model_directory.join("model.safetensors").exists()
        && model_directory.join("tokenizer.json").exists()
}

/// Shared wired infrastructure.
///
/// All concrete Infrastructure types are constructed here. The `Connection` is
/// a single `Arc<Mutex<Connection>>` — no connection pool is used (DoD /
/// database-design.md §8.2).
pub struct Infrastructure {
    pub connection: Arc<Mutex<Connection>>,
    pub doc_store: Arc<SqliteDocStore>,
    pub vec_store: Arc<SqliteVecStore>,
    pub unit_of_work: Arc<SqliteUnitOfWork>,
    pub cloner: Arc<Git2Cloner>,
    pub git_client: Arc<Git2GitClient>,
    pub parser_registry: Arc<DefaultParserRegistry>,
    pub preset_registry: Arc<YamlPresetRegistry>,
    pub config: PolydocsConfig,
    pub clone_root: PathBuf,
    /// Lazily-loaded shared embedder, memoized so every add/sync/search/eval/
    /// serve in the process reuses the same loaded model (and the same
    /// Candle-or-Null fallback decision) instead of re-downloading per builder.
    ///
    /// Only the **real** (`with_download`) resolution is cached here. The
    /// `no_embed=true` search path constructs a throwaway `NullEmbedder`
    /// locally and never populates or consults this cell, so a `--no-embed`
    /// search cannot poison index-time embedding for a later `add`/`sync`.
    embedder: OnceCell<Arc<dyn Embedder>>,
}

impl Infrastructure {
    /// Open the database at `db_path`, run migrations, and construct all
    /// concrete adapters. Panics if the database cannot be opened.
    pub fn build(
        db_path: Option<&std::path::Path>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let config = PolydocsConfig::load();
        let clone_root = resolve_clone_root();

        let conn = if let Some(path) = db_path {
            polydocs_infrastructure::dal::connection::open_connection(path)?
        } else {
            polydocs_infrastructure::dal::connection::open_default_connection()?
        };
        let connection = Arc::new(Mutex::new(conn));

        let doc_store = Arc::new(SqliteDocStore::new(Arc::clone(&connection)));
        let vec_store = Arc::new(SqliteVecStore::new(Arc::clone(&connection)));
        let unit_of_work = Arc::new(SqliteUnitOfWork::new(Arc::clone(&connection)));

        let token = crate::cli::auth::resolve_token()
            .ok()
            .map(|(token, _source)| token);
        let cloner = Arc::new(Git2Cloner::new(token));
        let git_client = Arc::new(Git2GitClient::from_sqlite_doc_store((*doc_store).clone()));

        let parser_registry = Arc::new(DefaultParserRegistry::new());

        // A user-supplied presets directory fully overrides the bundled set.
        // Otherwise we embed the curated presets shipped with the binary; an
        // empty registry is only the last-resort fallback when even the bundled
        // presets fail to load (they are validated in CI, so this is rare).
        let preset_registry = match resolve_presets_dir() {
            Some(dir) => Arc::new(YamlPresetRegistry::load(&dir)?),
            None => match YamlPresetRegistry::bundled() {
                Ok(registry) => Arc::new(registry),
                Err(error) => {
                    tracing::warn!(
                        "bundled presets failed to load, falling back to empty registry: {error}"
                    );
                    Arc::new(YamlPresetRegistry::empty())
                }
            },
        };

        Ok(Self {
            connection,
            doc_store,
            vec_store,
            unit_of_work,
            cloner,
            git_client,
            parser_registry,
            preset_registry,
            config,
            clone_root,
            embedder: OnceCell::new(),
        })
    }

    /// Resolve (and memoize) the shared real embedder.
    ///
    /// On first call this attempts `CandleEmbedder::with_download(...)`. When
    /// the model cannot be loaded (offline, download failure, missing files —
    /// `POLYDOCS_OFFLINE=1` with no cache) the error is logged and a
    /// `NullEmbedder` is substituted. The chosen embedder is cached in a
    /// `OnceCell`, so every subsequent add/sync/search/eval/serve reuses the
    /// same decision without retrying the download (LAYER 1 of the fallback).
    ///
    /// The returned `Arc<dyn Embedder>` is the type erased at the composition
    /// root: the Use Case layer never sees `CandleEmbedder`/`NullEmbedder`.
    ///
    /// Exposed (`pub`) so the composition-level offline-fallback contract test
    /// can assert the LAYER 1 `Err(error) =>` arm directly: under
    /// `POLYDOCS_OFFLINE=1` with no cached model this must resolve to a
    /// `NullEmbedder` without panicking. Production callers reach it only
    /// transitively via the `build_*_use_case` builders.
    pub async fn ensure_embedder(&self) -> Arc<dyn Embedder> {
        self.embedder
            .get_or_init(|| async {
                let model_directory = mini_lm_model_directory();
                // The download is a multi-second (~90 MB) hang on first run.
                // Surface a one-line progress notice on stderr so the CLI does
                // not appear frozen — but only when the model is not already
                // cached, otherwise `with_download` returns immediately and the
                // notice would be misleading.
                let download_expected = !model_files_present(&model_directory);
                if download_expected {
                    eprintln!("Downloading embedding model (~once)…");
                }
                match CandleEmbedder::with_download(&model_directory).await {
                    Ok(candle_embedder) => {
                        if download_expected {
                            eprintln!("Embedding model ready.");
                        }
                        Arc::new(candle_embedder) as Arc<dyn Embedder>
                    }
                    Err(error) => {
                        tracing::warn!(
                            "CandleEmbedder unavailable, falling back to FTS5-only: {error}"
                        );
                        Arc::new(NullEmbedder) as Arc<dyn Embedder>
                    }
                }
            })
            .await
            .clone()
    }

    /// Construct `SearchUseCase` wired to the shared infrastructure.
    ///
    /// When `no_embed` is `false` the returned use case performs hybrid
    /// FTS5 + vector search using the shared real embedder (which itself soft-
    /// falls-back to `NullEmbedder` when the model cannot be loaded). When
    /// `no_embed` is `true` it is wired with a throwaway `NullEmbedder` and
    /// degrades to FTS5-only search without ever attempting a model download.
    ///
    /// `EmbedPort = Arc<dyn Embedder>`: the concrete embedder is erased to a
    /// trait object at the composition root. The domain provides
    /// `impl<T: Embedder + ?Sized> Embedder for Arc<T>`, so `Arc<dyn Embedder>`
    /// satisfies the `EmbedPort: Embedder` bound. The use case's own
    /// `Arc<EmbedPort>` field is therefore `Arc<Arc<dyn Embedder>>`; the
    /// `Arc::new(embedder)` below produces exactly that nesting (do not
    /// "simplify" it away — the inner `Arc<dyn Embedder>` is the type param).
    pub async fn build_search_use_case(
        &self,
        no_embed: bool,
    ) -> SearchUseCase<SqliteDocStore, SqliteVecStore, Arc<dyn Embedder>> {
        let embedder: Arc<dyn Embedder> = if no_embed {
            Arc::new(NullEmbedder)
        } else {
            self.ensure_embedder().await
        };
        let rrf = RrfParameters {
            alpha: self.config.search.rrf_alpha,
            beta: self.config.search.rrf_beta,
            k: self.config.search.rrf_k,
        };
        SearchUseCase::with_config(
            Arc::clone(&self.doc_store),
            Arc::clone(&self.vec_store),
            Arc::new(embedder),
            rrf,
            polydocs_domain::StalenessThresholds::new(
                self.config.staleness.fresh_days,
                self.config.staleness.recent_days,
                self.config.staleness.stale_days,
            )
            .unwrap_or_default(),
        )
    }

    /// Construct `ListLibrariesUseCase`.
    pub fn build_list_libraries_use_case(&self) -> ListLibrariesUseCase<SqliteDocStore> {
        ListLibrariesUseCase::new(Arc::clone(&self.doc_store))
    }

    /// Construct `GetMetricsUseCase`.
    pub fn build_get_metrics_use_case(&self) -> GetMetricsUseCase<SqliteDocStore> {
        GetMetricsUseCase::new(Arc::clone(&self.doc_store))
    }

    /// Construct `ReadDocumentUseCase`.
    pub fn build_read_document_use_case(&self) -> ReadDocumentUseCase<SqliteDocStore> {
        ReadDocumentUseCase::new(Arc::clone(&self.doc_store))
    }

    /// Construct `AddLibraryUseCase` (preset-driven).
    ///
    /// Wired with the shared real embedder (`ensure_embedder`), so index-time
    /// chunks are vectorized via Candle. `EmbedPort` is erased to
    /// `Arc<dyn Embedder>`; the model-load fallback to `NullEmbedder` lives in
    /// `ensure_embedder`, and the per-call embed fallback lives in the use
    /// case (`embedding: None` on `embed_batch` failure).
    pub async fn build_add_library_use_case(
        &self,
    ) -> AddLibraryUseCase<
        SqliteUnitOfWork,
        Git2Cloner,
        DefaultParserRegistry,
        Arc<dyn Embedder>,
        SqliteDocStore,
    > {
        AddLibraryUseCase::new(
            Arc::clone(&self.unit_of_work),
            Arc::clone(&self.cloner),
            Arc::clone(&self.parser_registry),
            Arc::new(self.ensure_embedder().await),
            Arc::clone(&self.doc_store),
            self.clone_root.clone(),
            Arc::clone(&self.git_client) as Arc<dyn GitClient>,
        )
    }

    /// Construct `AddLibraryManualUseCase` (URL-driven).
    pub async fn build_add_library_manual_use_case(
        &self,
    ) -> AddLibraryManualUseCase<
        SqliteUnitOfWork,
        Git2Cloner,
        DefaultParserRegistry,
        Arc<dyn Embedder>,
        SqliteDocStore,
    > {
        AddLibraryManualUseCase::new(
            Arc::clone(&self.unit_of_work),
            Arc::clone(&self.cloner),
            Arc::clone(&self.parser_registry),
            Arc::new(self.ensure_embedder().await),
            Arc::clone(&self.doc_store),
            self.clone_root.clone(),
            Arc::clone(&self.git_client) as Arc<dyn GitClient>,
        )
    }

    /// Construct `EvalRetrievalUseCase` wired to the shared infrastructure.
    pub async fn build_eval_use_case(
        &self,
    ) -> EvalRetrievalUseCase<SqliteDocStore, SqliteVecStore, Arc<dyn Embedder>> {
        let rrf = RrfParameters {
            alpha: self.config.search.rrf_alpha,
            beta: self.config.search.rrf_beta,
            k: self.config.search.rrf_k,
        };
        EvalRetrievalUseCase::with_config(
            Arc::clone(&self.doc_store),
            Arc::clone(&self.vec_store),
            Arc::new(self.ensure_embedder().await),
            rrf,
            polydocs_domain::StalenessThresholds::new(
                self.config.staleness.fresh_days,
                self.config.staleness.recent_days,
                self.config.staleness.stale_days,
            )
            .unwrap_or_default(),
        )
    }

    /// Construct `CheckOutdatedUseCase` for the `polydocs outdated` command.
    /// Reuses the shared cloner / git client / doc store; no embedder or unit
    /// of work is needed because the remote check never re-indexes.
    pub fn build_check_outdated_use_case(
        &self,
    ) -> CheckOutdatedUseCase<Git2Cloner, Git2GitClient, SqliteDocStore> {
        CheckOutdatedUseCase::new(
            Arc::clone(&self.cloner),
            Arc::clone(&self.git_client),
            Arc::clone(&self.doc_store),
            self.clone_root.clone(),
        )
    }

    /// Construct `SyncLibraryUseCase`.
    pub async fn build_sync_library_use_case(
        &self,
    ) -> SyncLibraryUseCase<
        SqliteUnitOfWork,
        Git2Cloner,
        DefaultParserRegistry,
        Arc<dyn Embedder>,
        SqliteDocStore,
    > {
        SyncLibraryUseCase::new(
            Arc::clone(&self.unit_of_work),
            Arc::clone(&self.cloner),
            Arc::clone(&self.parser_registry),
            Arc::new(self.ensure_embedder().await),
            Arc::clone(&self.doc_store),
            self.clone_root.clone(),
            Arc::clone(&self.git_client) as Arc<dyn GitClient>,
        )
    }

    /// Construct a `RealMcpBackend` wired to the shared infrastructure.
    ///
    /// The returned value is `Clone + Send + Sync + 'static` and can be passed
    /// directly to `run_rmcp_stdio`.
    pub async fn build_mcp_backend(&self) -> RealMcpBackend {
        let search_use_case = Arc::new(self.build_search_use_case(false).await);
        let list_libraries_use_case = Arc::new(self.build_list_libraries_use_case());
        let read_document_use_case = Arc::new(self.build_read_document_use_case());
        RealMcpBackend {
            search_use_case,
            list_libraries_use_case,
            read_document_use_case,
        }
    }
}

// ── RealMcpBackend ───────────────────────────────────────────────────────────

/// Production `McpBackend` wired to the real infrastructure use cases.
///
/// All three `McpBackend` methods are synchronous (required by the trait) but
/// the underlying use cases are async.  We bridge using
/// `tokio::runtime::Handle::current().block_on(...)` — this is safe because
/// the MCP server runs inside a `#[tokio::main]` context, so the current
/// Handle is always available.
#[derive(Clone)]
pub struct RealMcpBackend {
    search_use_case: Arc<SearchUseCase<SqliteDocStore, SqliteVecStore, Arc<dyn Embedder>>>,
    list_libraries_use_case: Arc<ListLibrariesUseCase<SqliteDocStore>>,
    read_document_use_case: Arc<ReadDocumentUseCase<SqliteDocStore>>,
}

#[async_trait]
impl McpBackend for RealMcpBackend {
    async fn search(&self, arguments: Value) -> Result<Value, BackendFailure> {
        let query = arguments["query"]
            .as_str()
            .ok_or_else(|| BackendFailure {
                kind: McpErrorKind::InvalidParams,
                detail: "query is required".to_string(),
            })?
            .to_string();

        let library = arguments["library"].as_str().map(str::to_string);
        let limit = arguments["limit"].as_u64().map(|n| n as usize);
        let mode = arguments["mode"].as_str().map(|m| match m {
            "keyword" => SearchModeDto::Keyword,
            "semantic" => SearchModeDto::Semantic,
            _ => SearchModeDto::Hybrid,
        });

        let input = SearchInput {
            query,
            library,
            limit,
            mode,
        };

        let output = self
            .search_use_case
            .execute(input)
            .await
            .map_err(map_search_error)?;

        let results: Vec<Value> = output
            .results
            .into_iter()
            .map(|result| {
                let content = render_chunk_content(
                    &result.last_updated,
                    result.age_days,
                    &result.staleness_band,
                    &result.content,
                );
                json!({
                    "doc_id": result.doc_id,
                    "library": result.library,
                    "path": result.path,
                    "chunk_index": result.chunk_index,
                    "title": result.title,
                    "url": result.url,
                    "content": content,
                    "last_updated": result.last_updated,
                    "age_days": result.age_days,
                    "staleness_band": result.staleness_band,
                    "is_latest": result.is_latest,
                    "commits_behind": result.commits_behind,
                    "function_signatures": result.function_signatures,
                    "language": result.language,
                    "is_code": result.is_code,
                    "score": result.score,
                })
            })
            .collect();

        Ok(json!({ "results": results }))
    }

    async fn read(&self, arguments: Value) -> Result<Value, BackendFailure> {
        let doc_id = arguments["doc_id"].as_i64();
        let library = arguments["library"].as_str().map(str::to_string);
        let path = arguments["path"].as_str().map(str::to_string);
        let chunk_index = arguments["chunk_index"].as_u64().map(|n| n as u32);

        let input = ReadDocumentInput {
            doc_id,
            library,
            path,
            chunk_index,
        };

        let output = self
            .read_document_use_case
            .execute(input)
            .await
            .map_err(map_read_error)?;

        // Prepend the same staleness header the `search` tool renders so an agent
        // reading a whole document (or a single chunk) still sees the freshness
        // signal (finding #10). The read use case leaves `content` un-prefixed,
        // so this applies the header exactly once.
        let content = render_chunk_content(
            &output.last_updated,
            output.age_days,
            &output.staleness_band,
            &output.content,
        );

        Ok(json!({
            "library": output.library,
            "path": output.path,
            "chunk_index": output.chunk_index,
            "title": output.title,
            "url": output.url,
            "content": content,
            "last_updated": output.last_updated,
            "age_days": output.age_days,
            "staleness_band": output.staleness_band,
            "is_latest": output.is_latest,
            "commits_behind": output.commits_behind,
            "chunk_count": output.chunk_count,
            "function_signatures": output.function_signatures,
            "language": output.language,
            "is_code": output.is_code,
        }))
    }

    async fn list_libraries(&self, _arguments: Value) -> Result<Value, BackendFailure> {
        let input = ListLibrariesInput::default();

        let output = self
            .list_libraries_use_case
            .execute(input)
            .await
            .map_err(map_list_libraries_error)?;

        let libraries: Vec<Value> = output
            .libraries
            .into_iter()
            .map(|library| {
                json!({
                    "name": library.name,
                    "version": library.version,
                    "description": library.description,
                    "keywords": library.keywords,
                    "last_indexed": library.last_indexed,
                    "total_chunks": library.total_chunks,
                    "oldest_age_days": library.oldest_age_days,
                    "commits_behind": library.commits_behind,
                    "staleness_band": library.staleness_band,
                })
            })
            .collect();

        Ok(json!({ "libraries": libraries }))
    }
}

// ── Error mapping helpers ─────────────────────────────────────────────────────

fn map_search_error(error: SearchUseCaseError) -> BackendFailure {
    match error {
        SearchUseCaseError::LibraryNotFound { name, suggestions } => BackendFailure {
            kind: McpErrorKind::LibraryNotFound,
            detail: format!(
                "library not found: {name}{}",
                format_did_you_mean_suffix(&suggestions)
            ),
        },
        other => BackendFailure {
            kind: McpErrorKind::StorageFailure,
            detail: format!("search failed: {other}"),
        },
    }
}

/// Builds a trailing "; did you mean: X, Y, Z?" fragment for MCP error
/// messages, or an empty string when there are no suggestions.
fn format_did_you_mean_suffix(suggestions: &[String]) -> String {
    if suggestions.is_empty() {
        String::new()
    } else {
        format!("; did you mean: {}?", suggestions.join(", "))
    }
}

fn map_read_error(error: ReadDocumentUseCaseError) -> BackendFailure {
    match error {
        ReadDocumentUseCaseError::NotFound { doc_id } => BackendFailure {
            kind: McpErrorKind::DocumentNotFound,
            detail: format!("document not found: doc_id={doc_id:?}"),
        },
        ReadDocumentUseCaseError::LibraryNotFound { name, suggestions } => BackendFailure {
            kind: McpErrorKind::LibraryNotFound,
            detail: format!(
                "library not found: {name}{}",
                format_did_you_mean_suffix(&suggestions)
            ),
        },
        ReadDocumentUseCaseError::InvalidInput { reason } => BackendFailure {
            kind: McpErrorKind::InvalidParams,
            detail: reason,
        },
        other => BackendFailure {
            kind: McpErrorKind::StorageFailure,
            detail: format!("read failed: {other}"),
        },
    }
}

fn map_list_libraries_error(error: ListLibrariesUseCaseError) -> BackendFailure {
    BackendFailure {
        kind: McpErrorKind::StorageFailure,
        detail: format!("list_libraries failed: {error}"),
    }
}
