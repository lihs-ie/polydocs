use std::sync::Arc;

use chrono::Utc;
use polydocs_domain::{DocStore, StalenessBand, StalenessThresholds};

use crate::dto::{LibrarySummaryItem, ListLibrariesInput, ListLibrariesOutput};
use crate::error::ListLibrariesUseCaseError;

/// DD-104: ListLibrariesUseCase (UC-004 / UC-010).
///
/// Lists all indexed libraries enriched with:
/// - `total_chunks` — number of indexed document chunks.
/// - `last_indexed` — ISO 8601 timestamp of the last sync.
/// - `commits_behind` — remote commits not yet reflected in the index (0 when
///   unknown; GitClient calls happen in Sync, not List).
/// - `oldest_age_days` — staleness of the oldest chunk in the library.
///
/// When `commits_behind > 0`, the CLI presentation layer is expected to print
/// the hint: `Run 'polydocs sync <lib>' to update.`  (DoD requirement).
pub struct ListLibrariesUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    doc_store: Arc<DocStorePort>,
    /// Retained for future use in `oldest_age_days` computation per library.
    #[allow(dead_code)]
    staleness_thresholds: StalenessThresholds,
}

impl<DocStorePort> ListLibrariesUseCase<DocStorePort>
where
    DocStorePort: DocStore,
{
    pub fn new(doc_store: Arc<DocStorePort>) -> Self {
        Self {
            doc_store,
            staleness_thresholds: StalenessThresholds::default(),
        }
    }

    pub fn with_thresholds(doc_store: Arc<DocStorePort>, thresholds: StalenessThresholds) -> Self {
        Self {
            doc_store,
            staleness_thresholds: thresholds,
        }
    }

    /// Returns all indexed libraries with freshness metadata.
    ///
    /// `commits_behind` reflects the value stored by the last `polydocs
    /// outdated` remote check (0 when up to date or never checked).
    pub async fn execute(
        &self,
        _input: ListLibrariesInput,
    ) -> Result<ListLibrariesOutput, ListLibrariesUseCaseError> {
        let libraries = self.doc_store.list_libraries().await?;
        let now = Utc::now();

        let mut items = Vec::with_capacity(libraries.len());
        for library in &libraries {
            let total_chunks = self
                .doc_store
                .count_documents_by_library(&library.identifier)
                .await?;

            let last_indexed = library.last_synced_at.map(|dt| dt.to_rfc3339());

            // `oldest_age_days` derives from `last_synced_at` as a proxy
            // (the actual oldest document age requires fetching all documents,
            // which would be too expensive for a list operation).
            let oldest_age_days = library
                .last_synced_at
                .map(|dt| (now - dt).num_days().max(0) as u64);

            let staleness_band = staleness_band_label(
                oldest_age_days
                    .map(|age| staleness_band_from_age(age, &self.staleness_thresholds))
                    .unwrap_or(StalenessBand::Fresh),
            );

            // `commits_behind` is the value persisted by the last `polydocs
            // outdated` remote check (0 when up to date or never checked).
            let commits_behind: u64 = library.commits_behind;

            items.push(LibrarySummaryItem {
                name: library.identifier.as_str().to_string(),
                version: None,
                total_chunks,
                last_indexed,
                commits_behind,
                oldest_age_days,
                staleness_band,
                description: library.description.clone(),
                keywords: library.keywords.clone(),
            });
        }

        Ok(ListLibrariesOutput { libraries: items })
    }
}

fn staleness_band_from_age(age_days: u64, thresholds: &StalenessThresholds) -> StalenessBand {
    if age_days < thresholds.fresh_days as u64 {
        StalenessBand::Fresh
    } else if age_days < thresholds.recent_days as u64 {
        StalenessBand::Recent
    } else if age_days <= thresholds.stale_days as u64 {
        StalenessBand::Stale
    } else {
        StalenessBand::Outdated
    }
}

fn staleness_band_label(band: StalenessBand) -> String {
    match band {
        StalenessBand::Fresh => "fresh".to_string(),
        StalenessBand::Recent => "recent".to_string(),
        StalenessBand::Stale => "stale".to_string(),
        StalenessBand::Outdated => "outdated".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use polydocs_domain::{
        BaseUrl, DocsPath, Library, LibraryIdentifier, LibraryName,
        port::{DocStoreError, MockDocStore},
    };

    use super::*;
    use crate::dto::ListLibrariesInput;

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
    async fn returns_empty_list_when_no_libraries() {
        let mut doc_store = MockDocStore::new();
        doc_store.expect_list_libraries().returning(|| Ok(vec![]));

        let use_case = ListLibrariesUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ListLibrariesInput::default())
            .await
            .unwrap();

        assert!(output.libraries.is_empty());
    }

    #[tokio::test]
    async fn returns_library_with_total_chunks() {
        let library = make_library("tokio");

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_list_libraries()
            .returning(move || Ok(vec![library.clone()]));
        doc_store
            .expect_count_documents_by_library()
            .returning(|_| Ok(42));

        let use_case = ListLibrariesUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ListLibrariesInput::default())
            .await
            .unwrap();

        assert_eq!(output.libraries.len(), 1);
        let item = &output.libraries[0];
        assert_eq!(item.name, "tokio");
        assert_eq!(item.total_chunks, 42);
        assert_eq!(item.commits_behind, 0);
    }

    #[tokio::test]
    async fn surfaces_persisted_commits_behind() {
        let mut library = make_library("tokio");
        library.commits_behind = 4;
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_list_libraries()
            .returning(move || Ok(vec![library.clone()]));
        doc_store
            .expect_count_documents_by_library()
            .returning(|_| Ok(10));
        let use_case = ListLibrariesUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ListLibrariesInput::default())
            .await
            .unwrap();
        assert_eq!(output.libraries[0].commits_behind, 4);
    }

    #[tokio::test]
    async fn surfaces_description_and_keywords_from_library() {
        // Finding #11/#19: an agent must be able to disambiguate libraries by
        // their preset description + keywords through list_libraries.
        let mut library = make_library("nextjs");
        library.description = Some("The React Framework for the Web.".to_string());
        library.keywords = vec![
            "react".to_string(),
            "ssr".to_string(),
            "framework".to_string(),
        ];

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_list_libraries()
            .returning(move || Ok(vec![library.clone()]));
        doc_store
            .expect_count_documents_by_library()
            .returning(|_| Ok(7));

        let use_case = ListLibrariesUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ListLibrariesInput::default())
            .await
            .unwrap();

        assert_eq!(output.libraries.len(), 1);
        let item = &output.libraries[0];
        assert_eq!(
            item.description.as_deref(),
            Some("The React Framework for the Web."),
            "description must be surfaced from the library entity"
        );
        assert_eq!(
            item.keywords,
            vec![
                "react".to_string(),
                "ssr".to_string(),
                "framework".to_string()
            ],
            "keywords must be surfaced in their stored order"
        );
    }

    #[tokio::test]
    async fn defaults_description_to_none_and_keywords_to_empty() {
        // A library added without preset metadata must surface an empty keyword
        // list and a `None` description rather than panicking or omitting them.
        let library = make_library("tokio");

        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_list_libraries()
            .returning(move || Ok(vec![library.clone()]));
        doc_store
            .expect_count_documents_by_library()
            .returning(|_| Ok(0));

        let use_case = ListLibrariesUseCase::new(Arc::new(doc_store));
        let output = use_case
            .execute(ListLibrariesInput::default())
            .await
            .unwrap();

        let item = &output.libraries[0];
        assert_eq!(item.description, None);
        assert!(item.keywords.is_empty());
    }

    #[tokio::test]
    async fn propagates_doc_store_error() {
        let mut doc_store = MockDocStore::new();
        doc_store
            .expect_list_libraries()
            .returning(|| Err(DocStoreError::Sqlite("disk full".to_string())));

        let use_case = ListLibrariesUseCase::new(Arc::new(doc_store));
        let result = use_case.execute(ListLibrariesInput::default()).await;

        assert!(result.is_err());
    }
}
