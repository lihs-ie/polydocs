use async_trait::async_trait;
use polydocs_domain::{
    BlameEntry, CommitSha, DocStore, DocStoreError, DocsPath, Document, DocumentIdentifier,
    Embedding, Library, LibraryIdentifier, MetricsSummary, VectorStore, VectorStoreError,
};

struct FakeVectorStore;

#[async_trait]
impl VectorStore for FakeVectorStore {
    async fn upsert(
        &self,
        document: DocumentIdentifier,
        _embedding: &Embedding,
    ) -> Result<(), VectorStoreError> {
        assert_eq!(document.as_i64(), 1);
        Ok(())
    }

    async fn search<'a>(
        &self,
        _query: &Embedding,
        _library: Option<&'a LibraryIdentifier>,
        _limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, VectorStoreError> {
        Ok(vec![(DocumentIdentifier::from(1), 0.5)])
    }

    async fn delete(&self, document: DocumentIdentifier) -> Result<(), VectorStoreError> {
        assert_eq!(document.as_i64(), 1);
        Ok(())
    }

    async fn delete_by_library(
        &self,
        _library: &LibraryIdentifier,
    ) -> Result<(), VectorStoreError> {
        Ok(())
    }
}

struct FakeDocStore;

#[async_trait]
impl DocStore for FakeDocStore {
    async fn upsert_document(
        &self,
        document: &Document,
    ) -> Result<DocumentIdentifier, DocStoreError> {
        Ok(document.identifier)
    }

    async fn fts5_search<'a>(
        &self,
        _query: &str,
        _library: Option<&'a LibraryIdentifier>,
        _limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, DocStoreError> {
        Ok(vec![(DocumentIdentifier::from(1), -1.0)])
    }

    async fn fetch_documents(
        &self,
        _documents: &[DocumentIdentifier],
    ) -> Result<Vec<Document>, DocStoreError> {
        Ok(Vec::new())
    }

    async fn get_document_by_coords(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
        _chunk_index: u32,
    ) -> Result<Option<DocumentIdentifier>, DocStoreError> {
        Ok(None)
    }

    async fn delete_by_path(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
    ) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn get_library(
        &self,
        _identifier: &LibraryIdentifier,
    ) -> Result<Option<Library>, DocStoreError> {
        Ok(None)
    }

    async fn upsert_library(&self, _library: &Library) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn update_library_freshness(
        &self,
        _: &LibraryIdentifier,
        _: u64,
        _: &CommitSha,
        _: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError> {
        Ok(Vec::new())
    }

    async fn nearest_library(
        &self,
        _name: &str,
        _n: usize,
    ) -> Result<Vec<LibraryIdentifier>, DocStoreError> {
        Ok(Vec::new())
    }

    async fn delete_library(&self, _identifier: &LibraryIdentifier) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn get_blame_entry(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
        _sha: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError> {
        Ok(None)
    }

    async fn upsert_blame_entry(&self, _entry: &BlameEntry) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn gc_blame_cache(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
        _latest_sha: &CommitSha,
    ) -> Result<u64, DocStoreError> {
        Ok(0)
    }

    async fn delete_blame_cache_for_path(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
    ) -> Result<(), DocStoreError> {
        Ok(())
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
        Ok(Vec::new())
    }

    async fn count_chunks_by_path(
        &self,
        _library: &LibraryIdentifier,
        _path: &DocsPath,
    ) -> Result<u64, DocStoreError> {
        Ok(1)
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

#[tokio::test]
async fn search_ports_use_document_identifier() {
    let document = DocumentIdentifier::from(1);
    let embedding = Embedding::new(vec![0.0; Embedding::DIM]).unwrap();
    let library = LibraryIdentifier::new("rust-book").unwrap();
    let path = DocsPath::new("src/doc.md").unwrap();
    let sha = CommitSha::new("abcdef1").unwrap();

    FakeVectorStore.upsert(document, &embedding).await.unwrap();
    FakeVectorStore
        .search(&embedding, Some(&library), 10)
        .await
        .unwrap();
    FakeVectorStore.delete(document).await.unwrap();
    FakeVectorStore.delete_by_library(&library).await.unwrap();

    FakeDocStore
        .fts5_search("query", Some(&library), 10)
        .await
        .unwrap();
    FakeDocStore.fetch_documents(&[document]).await.unwrap();
    FakeDocStore.delete_by_path(&library, &path).await.unwrap();
    FakeDocStore.get_library(&library).await.unwrap();
    FakeDocStore.list_libraries().await.unwrap();
    FakeDocStore.delete_library(&library).await.unwrap();
    FakeDocStore
        .get_blame_entry(&library, &path, &sha)
        .await
        .unwrap();
    FakeDocStore
        .gc_blame_cache(&library, &path, &sha)
        .await
        .unwrap();
}

#[test]
fn search_error_display_messages_are_stable() {
    assert_eq!(
        VectorStoreError::DimensionMismatch {
            expected: 384,
            actual: 128
        }
        .to_string(),
        "dimension mismatch: expected 384, got 128"
    );
    assert_eq!(
        DocStoreError::Fts5SyntaxError {
            query: "\"unterminated".to_string()
        }
        .to_string(),
        "fts5 syntax error: \"unterminated"
    );
}
