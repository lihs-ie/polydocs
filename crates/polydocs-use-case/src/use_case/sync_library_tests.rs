//! Unit tests for `SyncLibraryUseCase`.
//!
//! Uses mockall-generated mocks from `polydocs-domain` (feature = "mock").

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use polydocs_domain::{
        BaseUrl, ClonerError, CommitSha, DocsPath, GitClient, Library, LibraryIdentifier,
        LibraryName, MockCloner, MockDocStore, MockEmbedder, MockGitClient, MockParserRegistry,
        MockUnitOfWork, MockUnitOfWorkRepositories, MockWriter, StalenessThresholds,
    };

    use crate::dto::SyncLibraryInput;
    use crate::error::SyncLibraryUseCaseError;
    use crate::use_case::sync_library::SyncLibraryUseCase;

    // ─────────────────────────────────────────────────────────────────────────
    // Helpers
    // ─────────────────────────────────────────────────────────────────────────

    fn make_library(identifier: &str, last_sha: Option<&str>) -> Library {
        Library {
            identifier: LibraryIdentifier::new(identifier).unwrap(),
            name: LibraryName::new(identifier).unwrap(),
            repo: BaseUrl::new("https://github.com/test/repo").unwrap(),
            branch: "main".to_string(),
            docs_path: DocsPath::new("docs").unwrap(),
            base_url: BaseUrl::new("https://docs.example.com").unwrap(),
            last_synced_sha: last_sha.map(|s| CommitSha::new(s).unwrap()),
            last_synced_at: None,
            origin_head_sha: None,
            commits_behind: 0,
            checked_at: None,
            staleness_thresholds: StalenessThresholds::default(),
            description: None,
            keywords: Vec::new(),
        }
    }

    fn sync_input(library_name: Option<&str>, force: bool) -> SyncLibraryInput {
        SyncLibraryInput {
            library_name: library_name.map(str::to_string),
            force,
            no_embed: true,
        }
    }

    fn make_use_case(
        cloner: MockCloner,
        doc_store: MockDocStore,
        uow_doc_store: MockDocStore,
        writer: MockWriter,
    ) -> SyncLibraryUseCase<
        MockUnitOfWork,
        MockCloner,
        MockParserRegistry,
        MockEmbedder,
        MockDocStore,
    > {
        let repositories = MockUnitOfWorkRepositories::new(uow_doc_store, writer);
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        SyncLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(cloner),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(doc_store),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        )
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Tests
    // ─────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn offline_mode_returns_offline_mode_active_error() {
        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = SyncLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(MockDocStore::new()),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        )
        .with_offline(true);

        let result = use_case.execute(sync_input(None, false)).await;

        assert!(
            matches!(result, Err(SyncLibraryUseCaseError::OfflineModeActive)),
            "expected OfflineModeActive, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn library_not_found_returns_not_found_error() {
        let mut doc_store = MockDocStore::new();
        doc_store.expect_get_library().returning(|_| Ok(None));

        let use_case = make_use_case(
            MockCloner::new(),
            doc_store,
            MockDocStore::new(),
            MockWriter::new(),
        );

        let result = use_case
            .execute(sync_input(Some("nonexistent"), false))
            .await;

        assert!(
            matches!(result, Err(SyncLibraryUseCaseError::NotFound { ref name }) if name == "nonexistent"),
            "expected NotFound, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn noop_when_sha_matches_remote() {
        let sha = "abc1234567890abc1234567890abc1234567890a";
        let library = make_library("mylib", Some(sha));

        let mut doc_store = MockDocStore::new();
        let library_clone = library.clone();
        doc_store
            .expect_get_library()
            .returning(move |_| Ok(Some(library_clone.clone())));

        let mut cloner = MockCloner::new();
        let sha_str = sha.to_string();
        cloner
            .expect_fetch_head_sha()
            .returning(move |_, _| Ok(CommitSha::new(&sha_str).unwrap()));

        let use_case = make_use_case(cloner, doc_store, MockDocStore::new(), MockWriter::new());

        let result = use_case.execute(sync_input(Some("mylib"), false)).await;

        assert!(result.is_ok(), "expected Ok, got: {result:?}");
        let output = result.unwrap();
        assert_eq!(output.synced_libraries.len(), 1);
        let sync_result = &output.synced_libraries[0];
        assert_eq!(sync_result.changed_file_count, 0);
        assert_eq!(sync_result.added_chunk_count, 0);
        assert_eq!(sync_result.removed_file_count, 0);
        assert_eq!(sync_result.new_sha, sha);
        assert_eq!(
            sync_result.skipped_file_count, 0,
            "a no-op sync skips no files"
        );
    }

    #[tokio::test]
    async fn force_flag_bypasses_noop_check_and_proceeds_to_cloner_diff() {
        let old_sha = "0000000000000000000000000000000000000001";
        let new_sha = "1111111111111111111111111111111111111111";
        let library = make_library("mylib", Some(old_sha));

        let mut doc_store = MockDocStore::new();
        let library_clone = library.clone();
        doc_store
            .expect_get_library()
            .returning(move |_| Ok(Some(library_clone.clone())));
        // force=true full-rebuild path lists tracked DB paths to compute the
        // deleted-file set; none are tracked in this unit scenario.
        doc_store
            .expect_list_document_paths_by_library()
            .returning(|_| Ok(vec![]));

        let mut cloner = MockCloner::new();
        let new_sha_str = new_sha.to_string();
        // fetch_head_sha returns a NEW sha
        cloner
            .expect_fetch_head_sha()
            .returning(move |_, _| Ok(CommitSha::new(&new_sha_str).unwrap()));
        // fetch_and_checkout updates the local clone to the new sha.
        cloner
            .expect_fetch_and_checkout()
            .returning(|_, _, _, _| Ok(()));
        // With force=true the impl rebuilds from the working tree (no diff_paths
        // call). diff_paths should NOT be called.

        // The docs_dir doesn't exist (temp_dir/mylib/docs), so collect returns empty.
        // UoW operations: write_documents (0 docs), upsert_library, gc_blame_cache (0 paths).
        let mut uow_doc_store = MockDocStore::new();
        uow_doc_store.expect_upsert_library().returning(|_| Ok(()));

        let mut writer = MockWriter::new();
        writer.expect_write_documents().returning(|_, _| Ok(0));

        let use_case = make_use_case(cloner, doc_store, uow_doc_store, writer);

        let result = use_case.execute(sync_input(Some("mylib"), true)).await;

        assert!(
            result.is_ok(),
            "expected Ok with force=true, got: {result:?}"
        );
        let output = result.unwrap();
        assert_eq!(output.synced_libraries[0].new_sha, new_sha);
    }

    #[tokio::test]
    async fn network_error_propagates_as_network_error() {
        let library = make_library("mylib", Some("abc1234def5678abc1234def5678abc1234def56"));

        let mut doc_store = MockDocStore::new();
        let library_clone = library.clone();
        doc_store
            .expect_get_library()
            .returning(move |_| Ok(Some(library_clone.clone())));

        let mut cloner = MockCloner::new();
        cloner
            .expect_fetch_head_sha()
            .returning(|_, _| Err(ClonerError::Network("connection refused".to_string())));

        let use_case = make_use_case(cloner, doc_store, MockDocStore::new(), MockWriter::new());

        let result = use_case.execute(sync_input(Some("mylib"), false)).await;

        assert!(
            matches!(
                result,
                Err(SyncLibraryUseCaseError::Network(ClonerError::Network(_)))
            ),
            "expected Network error, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn list_all_libraries_when_library_name_is_none() {
        let sha = "abc1234567890abc1234567890abc1234567890b";

        let lib1 = make_library("lib1", Some(sha));
        let lib2 = make_library("lib2", Some(sha));

        let mut doc_store = MockDocStore::new();
        let libs = vec![lib1.clone(), lib2.clone()];
        doc_store
            .expect_list_libraries()
            .returning(move || Ok(libs.clone()));

        let mut cloner = MockCloner::new();
        let sha_str = sha.to_string();
        cloner
            .expect_fetch_head_sha()
            .returning(move |_, _| Ok(CommitSha::new(&sha_str).unwrap()));

        let use_case = make_use_case(cloner, doc_store, MockDocStore::new(), MockWriter::new());

        // library_name = None → sync all
        let result = use_case.execute(sync_input(None, false)).await;

        assert!(result.is_ok(), "expected Ok, got: {result:?}");
        let output = result.unwrap();
        // Both libraries should report no-op (sha unchanged)
        assert_eq!(output.synced_libraries.len(), 2);
        assert!(
            output
                .synced_libraries
                .iter()
                .all(|r| r.changed_file_count == 0)
        );
    }

    #[tokio::test]
    async fn diff_path_failure_propagates_as_network_error() {
        let old_sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let new_sha_val = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let library = make_library("mylib", Some(old_sha));

        let mut doc_store = MockDocStore::new();
        let library_clone = library.clone();
        doc_store
            .expect_get_library()
            .returning(move |_| Ok(Some(library_clone.clone())));

        let mut cloner = MockCloner::new();
        let new_sha_str = new_sha_val.to_string();
        cloner
            .expect_fetch_head_sha()
            .returning(move |_, _| Ok(CommitSha::new(&new_sha_str).unwrap()));
        cloner
            .expect_fetch_and_checkout()
            .returning(|_, _, _, _| Ok(()));
        cloner
            .expect_diff_paths()
            .returning(|_, _, _, _| Err(ClonerError::Git("diff failed".to_string())));

        let use_case = make_use_case(cloner, doc_store, MockDocStore::new(), MockWriter::new());

        let result = use_case.execute(sync_input(Some("mylib"), false)).await;

        assert!(
            matches!(
                result,
                Err(SyncLibraryUseCaseError::Network(ClonerError::Git(_)))
            ),
            "expected Network(Git) error from diff_paths failure, got: {result:?}"
        );
    }
}
