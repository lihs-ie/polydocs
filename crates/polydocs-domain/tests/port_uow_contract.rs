use std::future::Future;
use std::pin::Pin;

use async_trait::async_trait;
use polydocs_domain::{
    BlameEntry, CommitSha, DocStore, DocStoreError, DocsPath, Document, DocumentIdentifier,
    Library, LibraryIdentifier, MetricsSummary, UnitOfWork, UnitOfWorkError,
    UnitOfWorkRepositories, Writer, WriterError,
};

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
        Ok(Vec::new())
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

    async fn get_library(&self, _: &LibraryIdentifier) -> Result<Option<Library>, DocStoreError> {
        Ok(None)
    }

    async fn upsert_library(&self, _: &Library) -> Result<(), DocStoreError> {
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

    async fn delete_library(&self, _: &LibraryIdentifier) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn get_blame_entry(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
        _: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError> {
        Ok(None)
    }

    async fn upsert_blame_entry(&self, _: &BlameEntry) -> Result<(), DocStoreError> {
        Ok(())
    }

    async fn gc_blame_cache(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
        _: &CommitSha,
    ) -> Result<u64, DocStoreError> {
        Ok(0)
    }

    async fn delete_blame_cache_for_path(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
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

struct FakeWriter;

#[async_trait]
impl Writer for FakeWriter {
    async fn write_documents(
        &self,
        _: &LibraryIdentifier,
        _: &[Document],
    ) -> Result<u64, WriterError> {
        Ok(0)
    }

    async fn delete_documents_by_path(
        &self,
        _: &LibraryIdentifier,
        _: &DocsPath,
    ) -> Result<u64, WriterError> {
        Ok(0)
    }
}

struct FakeRepositories {
    doc_store: FakeDocStore,
    writer: FakeWriter,
}

impl UnitOfWorkRepositories for FakeRepositories {
    fn doc_store(&self) -> &dyn DocStore {
        &self.doc_store
    }

    fn writer(&self) -> &dyn Writer {
        &self.writer
    }
}

struct FakeUnitOfWork;

impl UnitOfWork for FakeUnitOfWork {
    type Repositories<'a> = FakeRepositories;

    fn execute<'s, T>(
        &'s self,
        operation: Box<
            dyn for<'a> FnOnce(
                    &'a Self::Repositories<'a>,
                ) -> Pin<
                    Box<dyn Future<Output = Result<T, UnitOfWorkError>> + Send + 'a>,
                > + Send
                + 's,
        >,
    ) -> Pin<Box<dyn Future<Output = Result<T, UnitOfWorkError>> + Send + 's>>
    where
        T: Send + 's,
    {
        Box::pin(async move {
            let repos = FakeRepositories {
                doc_store: FakeDocStore,
                writer: FakeWriter,
            };
            operation(&repos).await
        })
    }
}

#[tokio::test]
async fn unit_of_work_repositories_expose_domain_ports() {
    let output = FakeUnitOfWork
        .execute(Box::new(|repos| {
            Box::pin(async move {
                repos
                    .doc_store()
                    .list_libraries()
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                repos
                    .writer()
                    .delete_documents_by_path(
                        &LibraryIdentifier::new("rust-book").unwrap(),
                        &DocsPath::new("src/doc.md").unwrap(),
                    )
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                Ok::<_, UnitOfWorkError>(7_u32)
            })
        }))
        .await
        .unwrap();

    assert_eq!(output, 7);
}

#[test]
fn unit_of_work_error_display_message_is_stable() {
    assert_eq!(
        UnitOfWorkError::Operation("failed".to_string()).to_string(),
        "operation error: failed"
    );
}
