use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use polydocs_domain::{
    BlameEntry, CommitSha, DocStore, DocStoreError, DocsPath, Document, DocumentIdentifier,
    Embedder, EmbedderError, Embedding, HybridSearchService, Library, LibraryIdentifier,
    MetricsSummary, RrfParameters, SearchMode, VectorStore, VectorStoreError,
};
use proptest::prelude::*;

#[derive(Clone, Default)]
struct FakeDocStore {
    fts_results: Vec<(DocumentIdentifier, f64)>,
    fts_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl DocStore for FakeDocStore {
    async fn upsert_document(&self, _: &Document) -> Result<DocumentIdentifier, DocStoreError> {
        unimplemented!()
    }

    async fn fts5_search<'a>(
        &self,
        _: &str,
        _: Option<&'a LibraryIdentifier>,
        _: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, DocStoreError> {
        self.fts_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.fts_results.clone())
    }

    async fn fetch_documents(
        &self,
        _: &[DocumentIdentifier],
    ) -> Result<Vec<Document>, DocStoreError> {
        unimplemented!()
    }

    async fn get_document_by_coords(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
        _: u32,
    ) -> Result<Option<DocumentIdentifier>, DocStoreError> {
        unimplemented!()
    }

    async fn delete_by_path(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
    ) -> Result<(), DocStoreError> {
        unimplemented!()
    }

    async fn get_library(&self, _: &LibraryIdentifier) -> Result<Option<Library>, DocStoreError> {
        unimplemented!()
    }

    async fn upsert_library(&self, _: &Library) -> Result<(), DocStoreError> {
        unimplemented!()
    }

    async fn update_library_freshness(
        &self,
        _: &LibraryIdentifier,
        _: u64,
        _: &CommitSha,
        _: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), DocStoreError> {
        unimplemented!()
    }

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError> {
        unimplemented!()
    }

    async fn nearest_library(
        &self,
        _: &str,
        _: usize,
    ) -> Result<Vec<LibraryIdentifier>, DocStoreError> {
        unimplemented!()
    }

    async fn delete_library(&self, _: &LibraryIdentifier) -> Result<(), DocStoreError> {
        unimplemented!()
    }

    async fn get_blame_entry(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
        _: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError> {
        unimplemented!()
    }

    async fn upsert_blame_entry(&self, _: &BlameEntry) -> Result<(), DocStoreError> {
        unimplemented!()
    }

    async fn gc_blame_cache(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
        _: &CommitSha,
    ) -> Result<u64, DocStoreError> {
        unimplemented!()
    }

    async fn delete_blame_cache_for_path(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
    ) -> Result<(), DocStoreError> {
        unimplemented!()
    }

    async fn count_documents_by_library(
        &self,
        _library: &LibraryIdentifier,
    ) -> Result<u64, DocStoreError> {
        Ok(0)
    }

    async fn list_document_paths_by_library(
        &self,
        _library: &LibraryIdentifier,
    ) -> Result<Vec<DocsPath>, DocStoreError> {
        unimplemented!()
    }

    async fn count_chunks_by_path(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
    ) -> Result<u64, DocStoreError> {
        unimplemented!()
    }

    async fn get_metrics_summary(
        &self,
        _window_hours: u32,
    ) -> Result<MetricsSummary, DocStoreError> {
        Ok(MetricsSummary {
            search_count: 0,
            avg_latency_ms: 0.0,
            p95_latency_ms: 0.0,
            index_error_count: 0,
        })
    }
}

#[derive(Clone, Default)]
struct FakeVectorStore {
    vector_results: Vec<(DocumentIdentifier, f64)>,
    error: Option<&'static str>,
    search_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl VectorStore for FakeVectorStore {
    async fn upsert(&self, _: DocumentIdentifier, _: &Embedding) -> Result<(), VectorStoreError> {
        unimplemented!()
    }

    async fn search<'a>(
        &self,
        _: &Embedding,
        _: Option<&'a LibraryIdentifier>,
        _: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, VectorStoreError> {
        self.search_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(message) = self.error {
            return Err(VectorStoreError::Backend(message.to_string()));
        }
        Ok(self.vector_results.clone())
    }

    async fn delete(&self, _: DocumentIdentifier) -> Result<(), VectorStoreError> {
        unimplemented!()
    }

    async fn delete_by_library(&self, _: &LibraryIdentifier) -> Result<(), VectorStoreError> {
        unimplemented!()
    }
}

#[derive(Clone, Default)]
struct FakeEmbedder {
    error: Option<&'static str>,
    embed_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl Embedder for FakeEmbedder {
    async fn embed(&self, _: &str) -> Result<Embedding, EmbedderError> {
        self.embed_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(message) = self.error {
            return Err(EmbedderError::InferenceFailed(message.to_string()));
        }
        Embedding::new(vec![0.0; Embedding::DIM])
            .map_err(|err| EmbedderError::InferenceFailed(err.to_string()))
    }

    async fn embed_batch<'a>(&self, _: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError> {
        unimplemented!()
    }
}

fn service(
    doc_store: FakeDocStore,
    vector_store: FakeVectorStore,
    embedder: FakeEmbedder,
) -> HybridSearchService<FakeDocStore, FakeVectorStore, FakeEmbedder> {
    HybridSearchService::new(doc_store, vector_store, embedder, RrfParameters::default())
}

fn document(value: i64) -> DocumentIdentifier {
    DocumentIdentifier::from(value)
}

#[tokio::test]
async fn hybrid_search_fuses_fts_and_vector_results_by_rrf() {
    let doc_store = FakeDocStore {
        fts_results: vec![(document(1), 1.0), (document(2), 0.5)],
        ..Default::default()
    };
    let vector_store = FakeVectorStore {
        vector_results: vec![(document(2), 0.9), (document(3), 0.8)],
        ..Default::default()
    };

    let results = service(doc_store, vector_store, FakeEmbedder::default())
        .search("query", None, 3, SearchMode::Hybrid)
        .await
        .unwrap();

    assert_eq!(results[0].document, document(2));
    assert!(
        results
            .windows(2)
            .all(|pair| pair[0].score >= pair[1].score)
    );
}

#[tokio::test]
async fn keyword_mode_skips_embedder_and_vector_store() {
    let vector_store = FakeVectorStore::default();
    let embedder = FakeEmbedder::default();
    let vector_calls = vector_store.search_calls.clone();
    let embed_calls = embedder.embed_calls.clone();

    let results = service(
        FakeDocStore {
            fts_results: vec![(document(1), 1.0)],
            ..Default::default()
        },
        vector_store,
        embedder,
    )
    .search("query", None, 10, SearchMode::Keyword)
    .await
    .unwrap();

    assert_eq!(results[0].document, document(1));
    assert_eq!(vector_calls.load(Ordering::SeqCst), 0);
    assert_eq!(embed_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn hybrid_mode_falls_back_to_keyword_results_when_embedder_fails() {
    let vector_store = FakeVectorStore::default();
    let vector_calls = vector_store.search_calls.clone();

    let results = service(
        FakeDocStore {
            fts_results: vec![(document(1), 1.0), (document(2), 0.5)],
            ..Default::default()
        },
        vector_store,
        FakeEmbedder {
            error: Some("model unavailable"),
            ..Default::default()
        },
    )
    .search("query", None, 10, SearchMode::Hybrid)
    .await
    .unwrap();

    assert_eq!(
        results
            .iter()
            .map(|result| result.document)
            .collect::<Vec<_>>(),
        vec![document(1), document(2)]
    );
    assert_eq!(vector_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn hybrid_mode_falls_back_to_keyword_results_when_vector_store_fails() {
    let results = service(
        FakeDocStore {
            fts_results: vec![(document(1), 1.0)],
            ..Default::default()
        },
        FakeVectorStore {
            error: Some("sqlite-vec unavailable"),
            ..Default::default()
        },
        FakeEmbedder::default(),
    )
    .search("query", None, 10, SearchMode::Hybrid)
    .await
    .unwrap();

    assert_eq!(results[0].document, document(1));
}

#[tokio::test]
async fn semantic_mode_skips_doc_store() {
    let doc_store = FakeDocStore::default();
    let fts_calls = doc_store.fts_calls.clone();

    let results = service(
        doc_store,
        FakeVectorStore {
            vector_results: vec![(document(2), 0.9)],
            ..Default::default()
        },
        FakeEmbedder::default(),
    )
    .search("query", None, 10, SearchMode::Semantic)
    .await
    .unwrap();

    assert_eq!(results[0].document, document(2));
    assert_eq!(fts_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn service_accepts_arc_dyn_port_injection() {
    let doc_store: Arc<dyn DocStore> = Arc::new(FakeDocStore {
        fts_results: vec![(document(1), 1.0)],
        ..Default::default()
    });
    let vector_store: Arc<dyn VectorStore> = Arc::new(FakeVectorStore::default());
    let embedder: Arc<dyn Embedder> = Arc::new(FakeEmbedder::default());
    let service =
        HybridSearchService::new(doc_store, vector_store, embedder, RrfParameters::default());

    let results = service
        .search("query", None, 10, SearchMode::Keyword)
        .await
        .unwrap();

    assert_eq!(results[0].document, document(1));
}

#[test]
fn rrf_parameters_default_to_sd005_values() {
    let parameters = RrfParameters::default();

    assert_eq!(parameters.alpha, 1.0);
    assert_eq!(parameters.beta, 1.0);
    assert_eq!(parameters.k, 60.0);
}

proptest! {
    #[test]
    fn rrf_scores_are_monotonically_non_increasing(
        fts in prop::collection::btree_set(1_i64..200, 1..50),
        vector in prop::collection::btree_set(1_i64..200, 1..50),
        limit in 0_usize..100,
    ) {
        let fts = fts.into_iter().map(|id| (document(id), 1.0)).collect();
        let vector = vector.into_iter().map(|id| (document(id), 1.0)).collect();
        let results = RrfParameters::default().fuse(fts, vector, limit);

        prop_assert!(results.len() <= limit);
        prop_assert!(results.windows(2).all(|pair| pair[0].score >= pair[1].score));
    }
}
