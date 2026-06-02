use std::sync::Arc;

use chrono::Utc;
use polydocs_domain::{
    DocStore, DocumentIdentifier, StalenessBand, StalenessCalculator, StalenessThresholds,
};

use crate::dto::{ReadDocumentInput, ReadDocumentOutput};
use crate::error::ReadDocumentUseCaseError;

/// DD-111: ReadDocumentUseCase (UC-001 / UC-004 MCP `read` tool).
///
/// Returns a single `Document` enriched with staleness metadata.
///
/// The caller may supply either:
/// - `doc_id` — the numeric primary key from the `documents` table.
/// - `(library, path, chunk_index)` — a logical triple that uniquely
///   identifies a chunk within a library.
///
/// At least one of the two lookup strategies must be provided;
/// `InvalidInput` is returned otherwise.
pub struct ReadDocumentUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    doc_store: Arc<DocStorePort>,
    #[allow(dead_code)]
    staleness_calculator: StalenessCalculator,
    default_thresholds: StalenessThresholds,
}

impl<DocStorePort> ReadDocumentUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    pub fn new(doc_store: Arc<DocStorePort>) -> Self {
        Self {
            doc_store,
            staleness_calculator: StalenessCalculator,
            default_thresholds: StalenessThresholds::default(),
        }
    }

    pub fn with_thresholds(doc_store: Arc<DocStorePort>, thresholds: StalenessThresholds) -> Self {
        Self {
            doc_store,
            staleness_calculator: StalenessCalculator,
            default_thresholds: thresholds,
        }
    }

    pub async fn execute(
        &self,
        input: ReadDocumentInput,
    ) -> Result<ReadDocumentOutput, ReadDocumentUseCaseError> {
        let document_identifier = self.resolve_identifier(&input)?;

        let mut documents = self
            .doc_store
            .fetch_documents(&[document_identifier])
            .await?;

        let document = documents.pop().ok_or(ReadDocumentUseCaseError::NotFound {
            doc_id: input.doc_id,
        })?;

        let now = Utc::now();
        let staleness_info =
            StalenessCalculator::calculate(&document, now, &self.default_thresholds, None, None, 0);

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
        })
    }

    // ── Identifier resolution ─────────────────────────────────────────────

    fn resolve_identifier(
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

        // Strategy 2: (library, path, chunk_index) — require all three fields.
        match (&input.library, &input.path, input.chunk_index) {
            (Some(_library), Some(_path), Some(_chunk_index)) => {
                // The DocStore does not yet expose a
                // `get_document_by_coords(library, path, chunk_index)` method.
                // In v1 we require `doc_id` for precise lookup; the triple
                // strategy is a convenience wrapper that is wired here for
                // future extension.
                Err(ReadDocumentUseCaseError::InvalidInput {
                    reason: "lookup by (library, path, chunk_index) is not yet supported \
                              in v1; supply doc_id instead"
                        .to_string(),
                })
            }
            _ => Err(ReadDocumentUseCaseError::InvalidInput {
                reason: "either doc_id or (library, path, chunk_index) must be provided"
                    .to_string(),
            }),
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
        ChunkContent, DocsPath, Document, DocumentIdentifier, FunctionSignature, LibraryIdentifier,
        Title, Url,
        port::{DocStoreError, MockDocStore},
    };

    use super::*;
    use crate::dto::ReadDocumentInput;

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
