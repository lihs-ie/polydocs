use std::sync::Arc;

use polydocs_domain::DocStore;

use crate::dto::{GetMetricsInput, GetMetricsOutput, LibraryMetricItem, MetricsFormatDto};
use crate::error::GetMetricsUseCaseError;

/// Window used for all 24 h metrics queries (fixed at 24 hours).
const METRICS_WINDOW_HOURS: u32 = 24;

/// DD-107: GetMetricsUseCase (UC-007 / UC-010).
///
/// Aggregates search and indexing statistics from the `metrics_events` table
/// and per-library chunk counts from the `documents` table.
///
/// # v1 limitations
///
/// - JSON format only; `--format prometheus` is accepted at the DTO level but
///   returns `GetMetricsUseCaseError::PrometheusNotImplemented` (exit code 64).
/// - `p95_latency_ms` is computed server-side by the `DocStore` implementation.
pub struct GetMetricsUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    doc_store: Arc<DocStorePort>,
}

impl<DocStorePort> GetMetricsUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    pub fn new(doc_store: Arc<DocStorePort>) -> Self {
        Self { doc_store }
    }

    pub async fn execute(
        &self,
        input: GetMetricsInput,
    ) -> Result<GetMetricsOutput, GetMetricsUseCaseError> {
        // v1: reject Prometheus format early (DoD).
        if matches!(input.format, Some(MetricsFormatDto::Prometheus)) {
            return Err(GetMetricsUseCaseError::PrometheusNotImplemented);
        }

        // Aggregate search / error stats for the last 24 h.
        let summary = self
            .doc_store
            .get_metrics_summary(METRICS_WINDOW_HOURS)
            .await?;

        // Per-library stats: chunk_count + last_indexed + last_synced_sha.
        let libraries = self.doc_store.list_libraries().await?;
        let mut library_stats = Vec::with_capacity(libraries.len());
        for library in &libraries {
            let chunk_count = self
                .doc_store
                .count_documents_by_library(&library.identifier)
                .await?;

            library_stats.push(LibraryMetricItem {
                library: library.identifier.as_str().to_string(),
                chunk_count,
                last_indexed: library.last_synced_at.map(|dt| dt.to_rfc3339()),
                last_synced_sha: library
                    .last_synced_sha
                    .as_ref()
                    .map(|sha| sha.as_str().to_string()),
            });
        }

        Ok(GetMetricsOutput {
            search_count_24h: summary.search_count,
            avg_latency_ms: summary.avg_latency_ms,
            p95_latency_ms: summary.p95_latency_ms,
            index_error_count_24h: summary.index_error_count,
            library_stats,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use polydocs_domain::{
        BaseUrl, DocsPath, Library, LibraryIdentifier, LibraryName,
        port::{DocStoreError, MetricsSummary, MockDocStore},
    };

    use super::*;
    use crate::dto::{GetMetricsInput, MetricsFormatDto};

    fn make_library(name: &str) -> Library {
        Library::new(
            LibraryIdentifier::new(name).unwrap(),
            LibraryName::new(name).unwrap(),
            BaseUrl::new("https://github.com/example/repo").unwrap(),
            "main".to_string(),
            DocsPath::new("docs").unwrap(),
            BaseUrl::new("https://example.com").unwrap(),
        )
    }

    #[tokio::test]
    async fn prometheus_format_returns_error() {
        let doc_store = MockDocStore::new();
        let use_case = GetMetricsUseCase::new(Arc::new(doc_store));
        let input = GetMetricsInput {
            format: Some(MetricsFormatDto::Prometheus),
        };
        let result = use_case.execute(input).await;
        assert!(matches!(
            result,
            Err(GetMetricsUseCaseError::PrometheusNotImplemented)
        ));
    }

    #[tokio::test]
    async fn returns_metrics_with_library_stats() {
        let library = make_library("serde");

        let summary = MetricsSummary {
            search_count: 10,
            avg_latency_ms: 42.0,
            p95_latency_ms: 99.0,
            index_error_count: 1,
        };

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_metrics_summary()
            .returning(move |_| Ok(summary.clone()));
        doc_store
            .expect_list_libraries()
            .returning(move || Ok(vec![library.clone()]));
        doc_store
            .expect_count_documents_by_library()
            .returning(|_| Ok(7));

        let use_case = GetMetricsUseCase::new(Arc::new(doc_store));
        let output = use_case.execute(GetMetricsInput::default()).await.unwrap();

        assert_eq!(output.search_count_24h, 10);
        assert_eq!(output.avg_latency_ms, 42.0);
        assert_eq!(output.p95_latency_ms, 99.0);
        assert_eq!(output.index_error_count_24h, 1);
        assert_eq!(output.library_stats.len(), 1);
        assert_eq!(output.library_stats[0].chunk_count, 7);
    }

    #[tokio::test]
    async fn json_format_is_accepted() {
        let summary = MetricsSummary {
            search_count: 0,
            avg_latency_ms: 0.0,
            p95_latency_ms: 0.0,
            index_error_count: 0,
        };

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_metrics_summary()
            .returning(move |_| Ok(summary.clone()));
        doc_store.expect_list_libraries().returning(|| Ok(vec![]));

        let use_case = GetMetricsUseCase::new(Arc::new(doc_store));
        let result = use_case
            .execute(GetMetricsInput {
                format: Some(MetricsFormatDto::Json),
            })
            .await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn propagates_doc_store_error() {
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_get_metrics_summary()
            .returning(|_| Err(DocStoreError::Sqlite("io error".to_string())));

        let use_case = GetMetricsUseCase::new(Arc::new(doc_store));
        let result = use_case.execute(GetMetricsInput::default()).await;
        assert!(result.is_err());
    }
}
