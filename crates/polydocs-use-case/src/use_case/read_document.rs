use std::sync::Arc;

use chrono::Utc;
use polydocs_domain::{
    DocStore, DocsPath, DocumentIdentifier, LibraryIdentifier, StalenessBand, StalenessCalculator,
    StalenessThresholds,
};

use crate::dto::{ReadDocumentInput, ReadDocumentOutput};
use crate::error::ReadDocumentUseCaseError;

/// DD-111: ReadDocumentUseCase (UC-001 / UC-004 MCP `read` tool).
///
/// Returns a single `Document` enriched with staleness metadata.
///
/// The caller may supply either:
/// - `doc_id` — the numeric primary key from the `documents` table. Returns
///   that single chunk.
/// - `(library, path, chunk_index)` — a logical key that identifies one chunk
///   of a file. Returns that single chunk.
/// - `(library, path)` with `chunk_index` omitted — returns the WHOLE file:
///   every chunk concatenated in `chunk_index` order (api-spec §3.3). This is
///   the common "read the full document" path an agent uses after `search`.
///
/// At least one of the two lookup strategies must be provided;
/// `InvalidInput` is returned otherwise.
pub struct ReadDocumentUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    doc_store: Arc<DocStorePort>,
    default_thresholds: StalenessThresholds,
}

impl<DocStorePort> ReadDocumentUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    pub fn new(doc_store: Arc<DocStorePort>) -> Self {
        Self {
            doc_store,
            default_thresholds: StalenessThresholds::default(),
        }
    }

    pub fn with_thresholds(doc_store: Arc<DocStorePort>, thresholds: StalenessThresholds) -> Self {
        Self {
            doc_store,
            default_thresholds: thresholds,
        }
    }

    pub async fn execute(
        &self,
        input: ReadDocumentInput,
    ) -> Result<ReadDocumentOutput, ReadDocumentUseCaseError> {
        // Full-document read: (library, path) with neither doc_id nor an explicit
        // chunk_index returns every chunk concatenated in order (api-spec §3.3).
        if input.doc_id.is_none() && input.chunk_index.is_none() {
            if let (Some(library_name), Some(path_str)) = (&input.library, &input.path) {
                return self.read_full_document(library_name, path_str).await;
            }
        }

        let document_identifier = self.resolve_identifier(&input).await?;

        let mut documents = self
            .doc_store
            .fetch_documents(&[document_identifier])
            .await?;

        let document = documents.pop().ok_or(ReadDocumentUseCaseError::NotFound {
            doc_id: input.doc_id,
        })?;

        let chunk_count = self
            .doc_store
            .count_chunks_by_path(&document.library, &document.path)
            .await
            .unwrap_or(1)
            .max(1);

        let now = Utc::now();
        // Local DB read (never network) so the chunk reflects the honest origin
        // comparison persisted by `polydocs outdated`; a lookup failure
        // soft-degrades to "freshness unknown".
        let library_record = self
            .doc_store
            .get_library(&document.library)
            .await
            .ok()
            .flatten();
        let staleness_info = StalenessCalculator::calculate(
            &document,
            now,
            &self.default_thresholds,
            library_record
                .as_ref()
                .and_then(|l| l.last_synced_sha.as_ref()),
            library_record
                .as_ref()
                .and_then(|l| l.origin_head_sha.as_ref()),
            library_record.as_ref().map_or(0, |l| l.commits_behind),
        );

        let band_str = staleness_band_label(staleness_info.staleness_band);

        Ok(ReadDocumentOutput {
            library: document.library.as_str().to_string(),
            path: document.path.as_str().to_string(),
            chunk_index: document.chunk_index,
            title: document.title.as_str().to_string(),
            url: document.url.as_str().to_string(),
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
            chunk_count,
        })
    }

    // ── Full-document (all-chunks) read ───────────────────────────────────

    /// Fetches every chunk of `(library, path)` and concatenates them in
    /// `chunk_index` order into a single document, aggregating function
    /// signatures across chunks. Backs the `read(library, path)` call with no
    /// `chunk_index` (api-spec §3.3).
    async fn read_full_document(
        &self,
        library_name: &str,
        path_str: &str,
    ) -> Result<ReadDocumentOutput, ReadDocumentUseCaseError> {
        let library_identifier = LibraryIdentifier::new(library_name).map_err(|error| {
            ReadDocumentUseCaseError::InvalidInput {
                reason: error.to_string(),
            }
        })?;
        let docs_path =
            DocsPath::new(path_str).map_err(|error| ReadDocumentUseCaseError::InvalidInput {
                reason: error.to_string(),
            })?;

        let chunk_count = self
            .doc_store
            .count_chunks_by_path(&library_identifier, &docs_path)
            .await?;
        if chunk_count == 0 {
            return Err(self.miss_for(&library_identifier, library_name).await);
        }

        // Resolve each chunk's identifier in order, then fetch the records.
        let mut identifiers = Vec::with_capacity(chunk_count as usize);
        for chunk_index in 0..chunk_count as u32 {
            if let Some(identifier) = self
                .doc_store
                .get_document_by_coords(&library_identifier, &docs_path, chunk_index)
                .await?
            {
                identifiers.push(identifier);
            }
        }
        if identifiers.is_empty() {
            return Err(ReadDocumentUseCaseError::NotFound { doc_id: None });
        }

        let mut documents = self.doc_store.fetch_documents(&identifiers).await?;
        if documents.is_empty() {
            return Err(ReadDocumentUseCaseError::NotFound { doc_id: None });
        }
        // `fetch_documents` does not guarantee ordering; sort by chunk_index so
        // the concatenation reproduces the source file's order.
        documents.sort_by_key(|document| document.chunk_index);

        // Concatenate chunk contents. Adjacent chunks were adjacent source lines,
        // so a single newline join reconstructs the original line sequence.
        let content = documents
            .iter()
            .map(|document| document.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        // Aggregate signatures across all chunks, de-duplicated, first-seen order.
        let mut seen = std::collections::HashSet::new();
        let mut function_signatures = Vec::new();
        for document in &documents {
            for signature in &document.function_signatures {
                let signature = signature.as_str().to_string();
                if seen.insert(signature.clone()) {
                    function_signatures.push(signature);
                }
            }
        }

        // Staleness is file-granular (every chunk shares the file's last_updated),
        // so the first document is representative.
        let head = &documents[0];
        let now = Utc::now();
        let library_record = self
            .doc_store
            .get_library(&head.library)
            .await
            .ok()
            .flatten();
        let staleness_info = StalenessCalculator::calculate(
            head,
            now,
            &self.default_thresholds,
            library_record
                .as_ref()
                .and_then(|l| l.last_synced_sha.as_ref()),
            library_record
                .as_ref()
                .and_then(|l| l.origin_head_sha.as_ref()),
            library_record.as_ref().map_or(0, |l| l.commits_behind),
        );

        Ok(ReadDocumentOutput {
            library: head.library.as_str().to_string(),
            path: head.path.as_str().to_string(),
            chunk_index: 0,
            title: head.title.as_str().to_string(),
            url: head.url.as_str().to_string(),
            content,
            last_updated: head.last_updated.to_rfc3339(),
            age_days: staleness_info.age_days,
            staleness_band: staleness_band_label(staleness_info.staleness_band).to_string(),
            is_latest: staleness_info.is_latest,
            commits_behind: staleness_info.commits_behind,
            function_signatures,
            language: head.language.clone(),
            is_code: head.is_code,
            chunk_count,
        })
    }

    // ── Identifier resolution ─────────────────────────────────────────────

    async fn resolve_identifier(
        &self,
        input: &ReadDocumentInput,
    ) -> Result<DocumentIdentifier, ReadDocumentUseCaseError> {
        // Strategy 1: numeric doc_id.
        if let Some(raw_id) = input.doc_id {
            if raw_id <= 0 {
                return Err(ReadDocumentUseCaseError::InvalidInput {
                    reason: format!("doc_id must be a positive integer, got {raw_id}"),
                });
            }
            return Ok(DocumentIdentifier::from(raw_id));
        }

        // Strategy 2: (library, path) logical key; chunk_index defaults to 0
        // (the first chunk of the file) when omitted, matching the MCP `read`
        // inputSchema which requires only `library + path`.
        match (&input.library, &input.path) {
            (Some(library_name), Some(path_str)) => {
                let library_identifier = LibraryIdentifier::new(library_name).map_err(|error| {
                    ReadDocumentUseCaseError::InvalidInput {
                        reason: error.to_string(),
                    }
                })?;
                let docs_path = DocsPath::new(path_str).map_err(|error| {
                    ReadDocumentUseCaseError::InvalidInput {
                        reason: error.to_string(),
                    }
                })?;
                let chunk_index = input.chunk_index.unwrap_or(0);

                match self
                    .doc_store
                    .get_document_by_coords(&library_identifier, &docs_path, chunk_index)
                    .await?
                {
                    Some(identifier) => Ok(identifier),
                    None => Err(self.miss_for(&library_identifier, library_name).await),
                }
            }
            _ => Err(ReadDocumentUseCaseError::InvalidInput {
                reason: "either doc_id or (library, path) must be provided".to_string(),
            }),
        }
    }

    // ── Miss classification ───────────────────────────────────────────────

    /// Builds the error for a `(library, path)` lookup that found no document.
    ///
    /// When the library itself is not indexed the caller most likely mistyped
    /// the name, so this mirrors `search`'s behaviour and returns a
    /// `LibraryNotFound` carrying "did you mean" suggestions (finding #14). When
    /// the library *is* indexed the path simply has no chunks, which stays a
    /// bare `NotFound`. A store failure while classifying degrades to the plain
    /// `NotFound` rather than masking the original miss.
    async fn miss_for(
        &self,
        library_identifier: &LibraryIdentifier,
        library_name: &str,
    ) -> ReadDocumentUseCaseError {
        match self.doc_store.get_library(library_identifier).await {
            Ok(Some(_)) => ReadDocumentUseCaseError::NotFound { doc_id: None },
            Ok(None) => self.library_not_found(library_name).await,
            Err(_) => ReadDocumentUseCaseError::NotFound { doc_id: None },
        }
    }

    /// Builds a `LibraryNotFound` error for `name`, populating up to three "did
    /// you mean" suggestions from the indexed library set via
    /// `DocStore::nearest_library`. A store failure while computing suggestions
    /// is non-fatal: the error is still returned, just without suggestions.
    /// Mirrors `SearchUseCase::library_not_found` for consistent behaviour
    /// across the `search` and `read` tools.
    async fn library_not_found(&self, name: &str) -> ReadDocumentUseCaseError {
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
        ReadDocumentUseCaseError::LibraryNotFound {
            name: name.to_string(),
            suggestions,
        }
    }
}

// ── Staleness band label ──────────────────────────────────────────────────────

fn staleness_band_label(band: StalenessBand) -> &'static str {
    match band {
        StalenessBand::Fresh => "fresh",
        StalenessBand::Recent => "recent",
        StalenessBand::Stale => "stale",
        StalenessBand::Outdated => "outdated",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;
    use polydocs_domain::{
        BaseUrl, ChunkContent, DocsPath, Document, DocumentIdentifier, FunctionSignature, Library,
        LibraryIdentifier, LibraryName, Title, Url,
        port::{DocStoreError, MockDocStore},
    };

    use super::*;
    use crate::dto::ReadDocumentInput;

    fn make_library(identifier: &LibraryIdentifier) -> Library {
        Library::new(
            identifier.clone(),
            LibraryName::new(identifier.as_str()).unwrap(),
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
            DocsPath::new("docs/guide.md").unwrap(),
            0,
            Title::new("Guide").unwrap(),
            ChunkContent::new("This is the guide content.").unwrap(),
            Url::new("https://example.com/docs/guide").unwrap(),
            1,
            20,
            Utc::now(),
            vec![FunctionSignature::new("fn read()").unwrap()],
            None,
        )
    }

    #[tokio::test]
    async fn returns_document_by_doc_id() {
        let doc_id = DocumentIdentifier::from(1);
        let doc = make_document(doc_id, "tokio");

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(3));
        doc_store.expect_get_library().returning(|_| Ok(None));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ReadDocumentInput {
                doc_id: Some(1),
                library: None,
                path: None,
                chunk_index: None,
            })
            .await
            .unwrap();

        assert_eq!(output.library, "tokio");
        assert_eq!(output.chunk_index, 0);
        assert_eq!(output.function_signatures, vec!["fn read()"]);
        assert_eq!(output.staleness_band, "fresh");
        assert_eq!(output.chunk_count, 3);
        // The test helper constructs the document with the entity defaults, so
        // the snippet-centric fields surface as None / false.
        assert_eq!(output.language, None);
        assert!(!output.is_code);
    }

    #[tokio::test]
    async fn returns_not_found_when_store_returns_empty() {
        let mut doc_store = MockDocStore::new();
        doc_store.expect_fetch_documents().returning(|_| Ok(vec![]));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: Some(999),
                library: None,
                path: None,
                chunk_index: None,
            })
            .await;

        assert!(matches!(
            result,
            Err(ReadDocumentUseCaseError::NotFound { .. })
        ));
    }

    #[tokio::test]
    async fn full_document_read_of_single_chunk_file() {
        let doc_id = DocumentIdentifier::from(7);
        let doc = make_document(doc_id, "tokio");

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_document_by_coords()
            .withf(|library, path, chunk_index| {
                library.as_str() == "tokio" && path.as_str() == "docs/guide.md" && *chunk_index == 0
            })
            .returning(|_, _, _| Ok(Some(DocumentIdentifier::from(7))));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(1));
        doc_store.expect_get_library().returning(|_| Ok(None));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: Some("tokio".to_string()),
                path: Some("docs/guide.md".to_string()),
                chunk_index: None,
            })
            .await
            .unwrap();

        assert_eq!(output.library, "tokio");
        assert_eq!(output.chunk_index, 0);
        assert_eq!(output.chunk_count, 1);
        // The full-document path surfaces the head document's snippet fields,
        // which default to None / false from the test helper.
        assert_eq!(output.language, None);
        assert!(!output.is_code);
    }

    #[tokio::test]
    async fn full_document_read_concatenates_all_chunks_in_order() {
        fn chunk(id: i64, chunk_index: u32, content: &str, signature: &str) -> Document {
            Document::new(
                DocumentIdentifier::from(id),
                LibraryIdentifier::new("tokio").unwrap(),
                DocsPath::new("docs/guide.md").unwrap(),
                chunk_index,
                Title::new("Guide").unwrap(),
                ChunkContent::new(content).unwrap(),
                Url::new("https://example.com/docs/guide").unwrap(),
                1,
                20,
                Utc::now(),
                vec![FunctionSignature::new(signature).unwrap()],
                None,
            )
        }

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(3));
        doc_store
            .expect_get_document_by_coords()
            .times(3)
            .returning(|_, _, chunk_index| {
                Ok(Some(DocumentIdentifier::from(10 + chunk_index as i64)))
            });
        // Returned out of chunk order to prove the use case sorts before joining.
        doc_store.expect_fetch_documents().returning(|_| {
            Ok(vec![
                chunk(12, 2, "Gamma", "fn three()"),
                chunk(10, 0, "Alpha", "fn one()"),
                chunk(11, 1, "Beta", "fn two()"),
            ])
        });
        doc_store.expect_get_library().returning(|_| Ok(None));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: Some("tokio".to_string()),
                path: Some("docs/guide.md".to_string()),
                chunk_index: None,
            })
            .await
            .unwrap();

        assert_eq!(output.content, "Alpha\nBeta\nGamma");
        assert_eq!(output.chunk_count, 3);
        assert_eq!(output.chunk_index, 0);
        assert_eq!(
            output.function_signatures,
            vec!["fn one()", "fn two()", "fn three()"]
        );
    }

    #[tokio::test]
    async fn library_path_miss_degrades_to_not_found_on_lookup_error() {
        // A (library, path) with no chunk_index drives the full-document path,
        // which first counts chunks; a path with zero chunks classifies the
        // miss via get_library. When that classification lookup itself fails,
        // the miss degrades to a bare NotFound rather than masking the error.
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(0));
        doc_store
            .expect_get_library()
            .returning(|_| Err(DocStoreError::Sqlite("disk error".to_string())));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: Some("tokio".to_string()),
                path: Some("docs/missing.md".to_string()),
                chunk_index: None,
            })
            .await;

        assert!(matches!(
            result,
            Err(ReadDocumentUseCaseError::NotFound { doc_id: None })
        ));
    }

    #[tokio::test]
    async fn unindexed_library_offers_did_you_mean() {
        // Reading with a library name that is not indexed must error with a
        // "did you mean" suggestion list sourced from nearest_library, mirroring
        // the search tool — not a bare NotFound (finding #14).
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(0));
        doc_store.expect_get_library().returning(|_| Ok(None));
        doc_store
            .expect_nearest_library()
            .withf(|name, n| name == "nextjss" && *n == 3)
            .returning(|_, _| Ok(vec![LibraryIdentifier::new("nextjs").unwrap()]));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: Some("nextjss".to_string()),
                path: Some("docs/guide.md".to_string()),
                chunk_index: None,
            })
            .await;

        match result {
            Err(ReadDocumentUseCaseError::LibraryNotFound { name, suggestions }) => {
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

    #[tokio::test]
    async fn indexed_library_path_miss_stays_not_found() {
        // When the library IS indexed but the path has no chunks, the result is
        // still a bare NotFound (no spurious did-you-mean for an existing lib).
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(0));
        doc_store
            .expect_get_library()
            .returning(|identifier| Ok(Some(make_library(identifier))));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: Some("tokio".to_string()),
                path: Some("docs/missing.md".to_string()),
                chunk_index: None,
            })
            .await;

        assert!(matches!(
            result,
            Err(ReadDocumentUseCaseError::NotFound { doc_id: None })
        ));
    }

    #[tokio::test]
    async fn explicit_chunk_index_is_forwarded() {
        let doc_id = DocumentIdentifier::from(7);
        let doc = make_document(doc_id, "tokio");

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_document_by_coords()
            .withf(|_, _, chunk_index| *chunk_index == 3)
            .returning(|_, _, _| Ok(Some(DocumentIdentifier::from(7))));
        doc_store
            .expect_fetch_documents()
            .returning(move |_| Ok(vec![doc.clone()]));
        doc_store
            .expect_count_chunks_by_path()
            .returning(|_, _| Ok(1));
        doc_store.expect_get_library().returning(|_| Ok(None));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: Some("tokio".to_string()),
                path: Some("docs/guide.md".to_string()),
                chunk_index: Some(3),
            })
            .await
            .unwrap();

        assert_eq!(output.library, "tokio");
    }

    #[tokio::test]
    async fn invalid_input_when_no_id_provided() {
        let doc_store = MockDocStore::new();
        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: None,
                library: None,
                path: None,
                chunk_index: None,
            })
            .await;

        assert!(matches!(
            result,
            Err(ReadDocumentUseCaseError::InvalidInput { .. })
        ));
    }

    #[tokio::test]
    async fn invalid_doc_id_returns_error() {
        let doc_store = MockDocStore::new();
        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: Some(-1),
                library: None,
                path: None,
                chunk_index: None,
            })
            .await;

        assert!(matches!(
            result,
            Err(ReadDocumentUseCaseError::InvalidInput { .. })
        ));
    }

    #[tokio::test]
    async fn propagates_store_error() {
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_fetch_documents()
            .returning(|_| Err(DocStoreError::Sqlite("disk error".to_string())));

        let use_case = ReadDocumentUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(ReadDocumentInput {
                doc_id: Some(1),
                library: None,
                path: None,
                chunk_index: None,
            })
            .await;

        assert!(matches!(result, Err(ReadDocumentUseCaseError::Store(_))));
    }
}
