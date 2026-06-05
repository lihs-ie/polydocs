use std::sync::Arc;
use std::sync::Once;

use chrono::Utc;
use polydocs_domain::{
    DocStore, DocStoreError, Embedder, HybridSearchError, HybridSearchService, Library,
    LibraryIdentifier, RrfParameters, ScoredDocument, SearchMode, StalenessBand,
    StalenessCalculator, StalenessThresholds, VectorStore,
};

use crate::dto::{SearchInput, SearchModeDto, SearchOutput, SearchResultItem};
use crate::error::SearchUseCaseError;

/// DD-101: SearchUseCase (UC-001).
///
/// Combines FTS5 keyword search and vector (semantic) search via
/// `HybridSearchService` and annotates each result with staleness metadata as
/// structured fields. Rendering the staleness header into the chunk text is a
/// presentation concern (`render_chunk_content`), so it is applied once at the
/// MCP boundary rather than here.
///
/// # Degraded modes
/// * `EmbedderError::Unavailable` — falls back to FTS5-only; returns `Ok`.
/// * `DocStoreError::Fts5SyntaxError` — tokenizes the query and retries with
///   `SearchMode::Keyword`; records a `degraded` event in `metrics_events` via
///   the caller's metrics sink (composition-root concern).
pub struct SearchUseCase<DocStorePort, VectorStorePort, EmbedPort>
where
    DocStorePort: DocStore,
    VectorStorePort: VectorStore,
    EmbedPort: Embedder,
{
    hybrid_search: HybridSearchService<Arc<DocStorePort>, Arc<VectorStorePort>, Arc<EmbedPort>>,
    doc_store: Arc<DocStorePort>,
    default_thresholds: StalenessThresholds,
}

impl<DocStorePort, VectorStorePort, EmbedPort>
    SearchUseCase<DocStorePort, VectorStorePort, EmbedPort>
where
    DocStorePort: DocStore,
    VectorStorePort: VectorStore,
    EmbedPort: Embedder,
{
    pub fn new(
        doc_store: Arc<DocStorePort>,
        vector_store: Arc<VectorStorePort>,
        embedder: Arc<EmbedPort>,
    ) -> Self {
        let hybrid_search = HybridSearchService::new(
            Arc::clone(&doc_store),
            vector_store,
            embedder,
            RrfParameters::default(),
        );
        Self {
            hybrid_search,
            doc_store,
            default_thresholds: StalenessThresholds::default(),
        }
    }

    /// Construct with custom RRF parameters and staleness thresholds.
    pub fn with_config(
        doc_store: Arc<DocStorePort>,
        vector_store: Arc<VectorStorePort>,
        embedder: Arc<EmbedPort>,
        rrf: RrfParameters,
        thresholds: StalenessThresholds,
    ) -> Self {
        let hybrid_search =
            HybridSearchService::new(Arc::clone(&doc_store), vector_store, embedder, rrf);
        Self {
            hybrid_search,
            doc_store,
            default_thresholds: thresholds,
        }
    }

    /// Execute the search use case.
    ///
    /// Returns `Ok(SearchOutput)` in all non-fatal situations, including the
    /// FTS5-only degraded mode triggered by `EmbedderError::Unavailable`.
    pub async fn execute(&self, input: SearchInput) -> Result<SearchOutput, SearchUseCaseError> {
        // Validate / normalise limit (DoD: min(input.limit, 20)).
        let limit = input.limit.unwrap_or(5).min(20);

        // Convert search mode DTO → domain type.
        let mode: SearchMode = input.mode.unwrap_or(SearchModeDto::Hybrid).into();

        // Resolve optional library filter. A filter that does not name an
        // indexed library is rejected with a "did you mean" suggestion list
        // (Jaro-Winkler nearest matches) instead of silently returning nothing.
        let library_identifier: Option<LibraryIdentifier> = if let Some(ref name) = input.library {
            let identifier = match LibraryIdentifier::new(name) {
                Ok(identifier) => identifier,
                // An invalid identifier cannot match any indexed library; treat
                // it the same as "not found" and offer fuzzy suggestions.
                Err(_) => return Err(self.library_not_found(name).await),
            };
            let exists = self
                .doc_store
                .get_library(&identifier)
                .await
                .map_err(SearchUseCaseError::Store)?
                .is_some();
            if !exists {
                return Err(self.library_not_found(name).await);
            }
            Some(identifier)
        } else {
            None
        };

        // Run the hybrid search, handling degraded and syntax-error cases.
        let scored_documents = self
            .run_search(&input.query, library_identifier.as_ref(), limit, mode)
            .await?;

        // Fetch full document records for the top-N results.
        let document_identifiers: Vec<_> = scored_documents.iter().map(|s| s.document).collect();
        let documents = self
            .doc_store
            .fetch_documents(&document_identifiers)
            .await
            .map_err(SearchUseCaseError::Store)?;

        let now = Utc::now();

        // Load each result's library once so staleness reflects the honest
        // origin comparison persisted by `polydocs outdated`. This is a local
        // DB read (never a network call), so the search path stays offline. A
        // lookup failure soft-degrades that result to "freshness unknown".
        let mut library_cache: std::collections::HashMap<String, Option<Library>> =
            std::collections::HashMap::new();
        for document in &documents {
            if let std::collections::hash_map::Entry::Vacant(slot) =
                library_cache.entry(document.library.as_str().to_string())
            {
                let library = self
                    .doc_store
                    .get_library(&document.library)
                    .await
                    .map_err(SearchUseCaseError::Store)?;
                slot.insert(library);
            }
        }

        // Build output items — zip preserves ranking order from HybridSearchService.
        let results: Vec<SearchResultItem> = documents
            .into_iter()
            .zip(scored_documents)
            .map(|(document, scored)| {
                let library = library_cache
                    .get(document.library.as_str())
                    .and_then(|entry| entry.as_ref());
                let staleness_info = StalenessCalculator::calculate(
                    &document,
                    now,
                    &self.default_thresholds,
                    library.and_then(|l| l.last_synced_sha.as_ref()),
                    library.and_then(|l| l.origin_head_sha.as_ref()),
                    library.map_or(0, |l| l.commits_behind),
                );
                build_result_item(document, staleness_info, scored.score)
            })
            .collect();

        Ok(SearchOutput { results })
    }

    /// Runs the actual search, applying the two degraded-mode fallback rules:
    ///
    /// 1. `DocStoreError::Fts5SyntaxError` → tokenise query and retry with
    ///    `SearchMode::Keyword`.
    /// 2. Any `EmbedderError` (surfaced as `HybridSearchError::Embedder`)
    ///    → `HybridSearchService::hybrid()` already falls back to FTS5-only
    ///    (the vector results are `unwrap_or_default()`), so hybrid mode is
    ///    handled inside the service.  For *semantic* mode we explicitly retry
    ///    as keyword so that a loaded-but-failing model (InferenceFailed /
    ///    Timeout / DownloadFailed / ModelNotFound), not just `Unavailable`,
    ///    degrades gracefully instead of hard-erroring the query.
    async fn run_search(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
        mode: SearchMode,
    ) -> Result<Vec<ScoredDocument>, SearchUseCaseError> {
        match self.hybrid_search.search(query, library, limit, mode).await {
            Ok(results) => Ok(results),

            // FTS5 syntax error: tokenise the query and retry as keyword-only.
            // The caller (Presentation layer) should record a `degraded` metrics
            // event with `error_kind=fts5_syntax` (§9.2 MEDIUM-9).
            Err(HybridSearchError::DocStore(DocStoreError::Fts5SyntaxError { .. })) => {
                let tokenized = tokenize_query(query);
                self.hybrid_search
                    .search(&tokenized, library, limit, SearchMode::Keyword)
                    .await
                    .map_err(SearchUseCaseError::Search)
            }

            // Any embedder failure for *semantic* mode — degrade to keyword
            // rather than surfacing the error. Wiring the real CandleEmbedder
            // means a loaded-but-failing model can now return InferenceFailed /
            // Timeout / DownloadFailed / ModelNotFound, not only Unavailable;
            // all of them must fall back to FTS5-only.
            //
            // Surface a one-line stderr warning the FIRST time this happens so
            // the agent knows results are keyword-only, not silently degraded.
            // (Hybrid mode already warns inside `HybridSearchService::hybrid`;
            // this covers the explicit semantic→keyword retry path.)
            Err(HybridSearchError::Embedder(_)) => {
                warn_keyword_only_degraded_once();
                self.hybrid_search
                    .search(query, library, limit, SearchMode::Keyword)
                    .await
                    .map_err(SearchUseCaseError::Search)
            }

            Err(other) => Err(SearchUseCaseError::Search(other)),
        }
    }

    /// Builds a `LibraryNotFound` error for `name`, populating up to three
    /// "did you mean" suggestions from the indexed library set via
    /// `DocStore::nearest_library`. A store failure while computing suggestions
    /// is non-fatal: the error is still returned, just without suggestions.
    async fn library_not_found(&self, name: &str) -> SearchUseCaseError {
        let suggestions = self
            .doc_store
            .nearest_library(name, 3)
            .await
            .map(|identifiers| {
                identifiers
                    .into_iter()
                    .map(|identifier| identifier.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default();
        SearchUseCaseError::LibraryNotFound {
            name: name.to_string(),
            suggestions,
        }
    }
}

// ── From impl for SearchModeDto → SearchMode ───────────────────────────────

impl From<SearchModeDto> for SearchMode {
    fn from(dto: SearchModeDto) -> Self {
        match dto {
            SearchModeDto::Hybrid => SearchMode::Hybrid,
            SearchModeDto::Keyword => SearchMode::Keyword,
            SearchModeDto::Semantic => SearchMode::Semantic,
        }
    }
}

// ── Helper: build a SearchResultItem with staleness prefix ─────────────────

fn build_result_item(
    document: polydocs_domain::Document,
    staleness_info: polydocs_domain::StalenessInfo,
    score: f64,
) -> SearchResultItem {
    let band_str = staleness_band_label(staleness_info.staleness_band);

    SearchResultItem {
        doc_id: document.identifier.as_i64(),
        library: document.library.as_str().to_string(),
        path: document.path.as_str().to_string(),
        chunk_index: document.chunk_index,
        title: document.title.as_str().to_string(),
        url: document.url.as_str().to_string(),
        // Raw chunk content. Rendering the staleness header is a presentation
        // concern: the MCP backend applies `render_chunk_content` exactly once,
        // so search and read stay consistent and the header is never
        // double-prefixed (it previously was, in two different date formats).
        content: document.content.as_str().to_string(),
        last_updated: document.last_updated.to_rfc3339(),
        age_days: staleness_info.age_days,
        staleness_band: band_str.to_string(),
        is_latest: staleness_info.is_latest,
        commits_behind: staleness_info.commits_behind,
        function_signatures: document
            .function_signatures
            .iter()
            .map(|sig| sig.as_str().to_string())
            .collect(),
        language: document.language.clone(),
        is_code: document.is_code,
        score,
    }
}

fn staleness_band_label(band: StalenessBand) -> &'static str {
    match band {
        StalenessBand::Fresh => "fresh",
        StalenessBand::Recent => "recent",
        StalenessBand::Stale => "stale",
        StalenessBand::Outdated => "outdated",
    }
}

/// Strips FTS5-incompatible characters and returns a space-joined keyword query.
///
/// Removes: `"`, `*`, `(`, `)`, `-`, `+`, `^`, `~`, `:`, `AND`, `OR`, `NOT`
/// (as standalone tokens).  The result is safe to pass to a plain FTS5 MATCH.
fn tokenize_query(query: &str) -> String {
    query
        .split_whitespace()
        .filter(|token| !matches!(*token, "AND" | "OR" | "NOT"))
        .map(|token| {
            token
                .chars()
                .filter(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '\'' | '.'))
                .collect::<String>()
        })
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The one-line warning emitted (to stderr) when a query degrades to
/// keyword-only because the embedding model is unavailable or failing.
fn keyword_only_degraded_warning() -> &'static str {
    "warn: embedding model unavailable; search running in keyword-only (FTS5) mode"
}

/// Emits [`keyword_only_degraded_warning`] to STDERR exactly once per process.
///
/// MCP uses STDOUT for protocol JSON, so the warning must never touch stdout.
/// The `Once` gate keeps a long-lived server from spamming the same line on
/// every degraded query while still signalling the condition the first time.
fn warn_keyword_only_degraded_once() {
    static WARNED: Once = Once::new();
    WARNED.call_once(|| {
        eprintln!("{}", keyword_only_degraded_warning());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── tokenize_query unit tests ──────────────────────────────────────────

    #[test]
    fn tokenize_strips_fts5_operators() {
        assert_eq!(
            tokenize_query("foo AND bar OR baz NOT qux"),
            "foo bar baz qux"
        );
    }

    #[test]
    fn tokenize_strips_special_characters() {
        assert_eq!(
            tokenize_query("serde::Serialize + Clone"),
            "serdeSerialize Clone"
        );
    }

    #[test]
    fn tokenize_preserves_alphanumeric_and_underscore() {
        assert_eq!(tokenize_query("my_func hello world"), "my_func hello world");
    }

    #[test]
    fn tokenize_empty_query_returns_empty() {
        assert_eq!(tokenize_query(""), "");
    }

    #[test]
    fn tokenize_query_with_only_special_chars() {
        assert_eq!(tokenize_query("() * ^"), "");
    }

    // ── staleness_band_label ───────────────────────────────────────────────

    #[test]
    fn band_label_round_trips() {
        assert_eq!(staleness_band_label(StalenessBand::Fresh), "fresh");
        assert_eq!(staleness_band_label(StalenessBand::Recent), "recent");
        assert_eq!(staleness_band_label(StalenessBand::Stale), "stale");
        assert_eq!(staleness_band_label(StalenessBand::Outdated), "outdated");
    }

    // ── keyword-only degradation warning ──────────────────────────────────

    #[test]
    fn keyword_only_warning_is_actionable_and_names_the_mode() {
        let warning = keyword_only_degraded_warning();
        assert!(
            warning.starts_with("warn:"),
            "the line must be recognisably a warning, got: {warning}"
        );
        assert!(
            warning.contains("embedding model"),
            "the warning must name the embedding model as the unavailable component, got: {warning}"
        );
        assert!(
            warning.contains("keyword-only") && warning.contains("FTS5"),
            "the warning must state the keyword-only (FTS5) fallback, got: {warning}"
        );
    }

    #[test]
    fn warn_keyword_only_degraded_once_is_idempotent() {
        // Calling the gated emitter repeatedly must not panic; the `Once` gate
        // ensures at most one stderr line per process (de-spam contract).
        warn_keyword_only_degraded_once();
        warn_keyword_only_degraded_once();
    }

    // ── From<SearchModeDto> for SearchMode ────────────────────────────────

    #[test]
    fn search_mode_dto_converts_correctly() {
        assert_eq!(SearchMode::from(SearchModeDto::Hybrid), SearchMode::Hybrid);
        assert_eq!(
            SearchMode::from(SearchModeDto::Keyword),
            SearchMode::Keyword
        );
        assert_eq!(
            SearchMode::from(SearchModeDto::Semantic),
            SearchMode::Semantic
        );
    }
}

#[cfg(test)]
mod integration_tests {
    use std::sync::Arc;

    use chrono::Utc;
    use polydocs_domain::{
        BaseUrl, ChunkContent, DocsPath, Document, DocumentIdentifier, Embedding,
        FunctionSignature, Library, LibraryIdentifier, LibraryName, Title, Url,
        port::{DocStoreError, EmbedderError, MockDocStore, MockEmbedder, MockVectorStore},
    };

    use super::*;
    use crate::dto::{SearchInput, SearchModeDto};

    fn make_library(name: &str) -> Library {
        Library::new(
            LibraryIdentifier::new(name).unwrap(),
            LibraryName::new(name).unwrap(),
            BaseUrl::new("https://github.com/example/repo").unwrap(),
            "main".to_string(),
            DocsPath::new("docs").unwrap(),
            BaseUrl::new("https://example.com/docs").unwrap(),
        )
    }

    fn make_document(identifier: DocumentIdentifier, library: &str) -> Document {
        Document::new(
            identifier,
            LibraryIdentifier::new(library).unwrap(),
            DocsPath::new("docs/index.md").unwrap(),
            0,
            Title::new("Test Title").unwrap(),
            ChunkContent::new("Some content here.").unwrap(),
            Url::new("https://example.com/docs").unwrap(),
            1,
            10,
            Utc::now(),
            vec![FunctionSignature::new("fn foo()").unwrap()],
            None,
        )
    }

    fn make_use_case(
        doc_store: MockDocStore,
        vector_store: MockVectorStore,
        embedder: MockEmbedder,
    ) -> SearchUseCase<MockDocStore, MockVectorStore, MockEmbedder> {
        SearchUseCase::new(
            Arc::new(doc_store),
            Arc::new(vector_store),
            Arc::new(embedder),
        )
    }

    #[tokio::test]
    async fn returns_results_with_raw_content_and_staleness_fields() {
        let doc_id = DocumentIdentifier::from(1);
        let doc = make_document(doc_id, "tokio");
        let embedding = Embedding::new(vec![0.1; 384]).unwrap();

        let mut doc_store = MockDocStore::new();
        // The "tokio" library filter is resolved against the index first.
        doc_store
            .expect_get_library()
            .returning(|_| Ok(Some(make_library("tokio"))));
        doc_store
            .expect_fts5_search()
            .returning(move |_, _, _| Ok(vec![(doc_id, 0.9)]));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));

        let mut vector_store = MockVectorStore::new();
        vector_store
            .expect_search()
            .returning(move |_, _, _| Ok(vec![(doc_id, 0.8)]));

        let mut embedder = MockEmbedder::new();
        embedder
            .expect_embed()
            .returning(move |_| Ok(embedding.clone()));

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "tokio async runtime".to_string(),
            library: Some("tokio".to_string()),
            limit: Some(5),
            mode: Some(SearchModeDto::Hybrid),
        };

        let output = use_case.execute(input).await.unwrap();
        assert_eq!(output.results.len(), 1);

        let item = &output.results[0];
        assert_eq!(item.doc_id, 1);
        // The use case returns RAW content; the staleness header is a
        // presentation concern rendered once at the MCP boundary.
        assert_eq!(item.content, "Some content here.");
        assert!(
            !item.content.contains("[updated:"),
            "use-case content must not carry a staleness header; got {:?}",
            item.content
        );
        assert_eq!(item.staleness_band, "fresh");
        assert_eq!(item.function_signatures, vec!["fn foo()"]);
        // The test helper builds the document with entity defaults, so the
        // snippet-centric fields surface as None / false.
        assert_eq!(item.language, None);
        assert!(!item.is_code);
    }

    #[tokio::test]
    async fn limit_is_capped_at_20() {
        // Verify that requesting limit=100 is capped to 20 before the store is
        // called. Hybrid mode doubles the per-store limit to 2*cap=40 so that RRF
        // has enough candidates; we assert fts5_search receives exactly 40.
        let doc_id = DocumentIdentifier::from(2);
        let doc = make_document(doc_id, "serde");
        let embedding = Embedding::new(vec![0.0; 384]).unwrap();

        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));
        doc_store
            .expect_fts5_search()
            .withf(|_, _, limit| *limit == 40)
            .returning(move |_, _, _| Ok(vec![(doc_id, 1.0)]));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));

        let mut vector_store = MockVectorStore::new();
        vector_store
            .expect_search()
            .withf(|_, _, limit| *limit == 40)
            .returning(move |_, _, _| Ok(vec![]));

        let mut embedder = MockEmbedder::new();
        embedder
            .expect_embed()
            .returning(move |_| Ok(embedding.clone()));

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "serialisation".to_string(),
            library: None,
            limit: Some(100),
            mode: None,
        };

        let output = use_case.execute(input).await.unwrap();
        assert_eq!(output.results.len(), 1);
    }

    #[tokio::test]
    async fn fts5_syntax_error_triggers_keyword_retry() {
        let doc_id = DocumentIdentifier::from(3);
        let doc = make_document(doc_id, "axum");

        let call_count = 0usize;
        let doc_id_clone = doc_id;

        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));
        // First call → syntax error; second call → success.
        doc_store.expect_fts5_search().times(2).returning({
            let mut count = 0usize;
            move |_, _, _| {
                count += 1;
                if count == 1 {
                    Err(DocStoreError::Fts5SyntaxError {
                        query: "axum:handler*".to_string(),
                    })
                } else {
                    Ok(vec![(doc_id_clone, 0.7)])
                }
            }
        });
        let _ = call_count;
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));

        let mut vector_store = MockVectorStore::new();
        // Keyword mode does not call vector_store.
        vector_store.expect_search().times(0);

        let mut embedder = MockEmbedder::new();
        // embed() may be called once for the initial hybrid attempt before the
        // fts5 error, but the mock is permissive.
        embedder
            .expect_embed()
            .returning(|_| Ok(Embedding::new(vec![0.0; 384]).unwrap()));

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "axum:handler*".to_string(),
            library: None,
            limit: None,
            mode: Some(SearchModeDto::Keyword),
        };

        let output = use_case.execute(input).await.unwrap();
        assert_eq!(output.results.len(), 1);
    }

    #[tokio::test]
    async fn embedder_unavailable_falls_back_to_keyword() {
        let doc_id = DocumentIdentifier::from(4);
        let doc = make_document(doc_id, "clap");

        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));
        doc_store
            .expect_fts5_search()
            .returning(move |_, _, _| Ok(vec![(doc_id, 0.5)]));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));

        let mut vector_store = MockVectorStore::new();
        vector_store.expect_search().times(0);

        let mut embedder = MockEmbedder::new();
        embedder
            .expect_embed()
            .returning(|_| Err(EmbedderError::Unavailable));

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "argument parser".to_string(),
            library: None,
            limit: None,
            mode: Some(SearchModeDto::Semantic),
        };

        // Must return Ok even though the embedder is unavailable.
        let output = use_case.execute(input).await.unwrap();
        assert_eq!(output.results.len(), 1);
    }

    #[tokio::test]
    async fn embedder_inference_failure_falls_back_to_keyword() {
        let doc_id = DocumentIdentifier::from(4);
        let doc = make_document(doc_id, "clap");

        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));
        doc_store
            .expect_fts5_search()
            .returning(move |_, _, _| Ok(vec![(doc_id, 0.5)]));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));

        let mut vector_store = MockVectorStore::new();
        vector_store.expect_search().times(0);

        let mut embedder = MockEmbedder::new();
        embedder
            .expect_embed()
            .returning(|_| Err(EmbedderError::InferenceFailed("model crashed".to_string())));

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "argument parser".to_string(),
            library: None,
            limit: None,
            mode: Some(SearchModeDto::Semantic),
        };

        // A loaded-but-failing model (InferenceFailed, not just Unavailable)
        // must still degrade to keyword and return Ok rather than erroring.
        let output = use_case.execute(input).await.unwrap();
        assert_eq!(output.results.len(), 1);
    }

    #[tokio::test]
    async fn stale_content_is_flagged_via_staleness_band() {
        let doc_id = DocumentIdentifier::from(5);
        // Create a document that is 400 days old → Stale band.
        let old_date = Utc::now() - chrono::Duration::days(400);
        let mut doc = make_document(doc_id, "reqwest");
        doc.last_updated = old_date;

        let embedding = Embedding::new(vec![0.1; 384]).unwrap();

        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));
        doc_store
            .expect_fts5_search()
            .returning(move |_, _, _| Ok(vec![(doc_id, 0.6)]));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));

        let mut vector_store = MockVectorStore::new();
        vector_store
            .expect_search()
            .returning(move |_, _, _| Ok(vec![]));

        let mut embedder = MockEmbedder::new();
        embedder
            .expect_embed()
            .returning(move |_| Ok(embedding.clone()));

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "http client".to_string(),
            library: None,
            limit: None,
            mode: Some(SearchModeDto::Hybrid),
        };

        let output = use_case.execute(input).await.unwrap();
        assert_eq!(output.results.len(), 1);
        let item = &output.results[0];
        // The use case flags staleness via structured fields; the presentation
        // layer (render_chunk_content) turns a stale/outdated band into the
        // human-readable warning. Content itself stays raw.
        assert!(
            matches!(item.staleness_band.as_str(), "stale" | "outdated"),
            "a 400-day-old doc must be flagged as a warning band; got {:?}",
            item.staleness_band
        );
        assert!(
            item.age_days >= 365,
            "expected a large age; got {}",
            item.age_days
        );
        assert!(
            !item.content.contains("[updated:") && !item.content.contains("⚠️"),
            "use-case content must be raw; got {:?}",
            item.content
        );
    }

    #[tokio::test]
    async fn unindexed_library_filter_returns_not_found_with_suggestions() {
        // Searching with --library naming an unindexed library must error with
        // a "did you mean" suggestion list sourced from nearest_library, not
        // silently return zero results.
        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));
        doc_store
            .expect_nearest_library()
            .withf(|name, n| name == "nextjss" && *n == 3)
            .returning(|_, _| Ok(vec![LibraryIdentifier::new("nextjs").unwrap()]));

        let vector_store = MockVectorStore::new();
        let embedder = MockEmbedder::new();

        let use_case = make_use_case(doc_store, vector_store, embedder);
        let input = SearchInput {
            query: "routing".to_string(),
            library: Some("nextjss".to_string()),
            limit: None,
            mode: Some(SearchModeDto::Hybrid),
        };

        match use_case.execute(input).await {
            Err(SearchUseCaseError::LibraryNotFound { name, suggestions }) => {
                assert_eq!(name, "nextjss");
                assert_eq!(
                    suggestions,
                    vec!["nextjs".to_string()],
                    "LibraryNotFound must carry the nearest suggestion"
                );
            }
            other => panic!("expected LibraryNotFound with suggestions, got: {other:?}"),
        }
    }
}
