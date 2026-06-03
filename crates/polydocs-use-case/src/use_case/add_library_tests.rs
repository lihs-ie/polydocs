//! Unit tests for `AddLibraryUseCase` and `AddLibraryManualUseCase`.
//!
//! Uses mockall-generated mocks from `polydocs-domain` (feature = "mock").
//! All tests are synchronous-free and use `tokio::test` for async.

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use polydocs_domain::{
        BaseUrl, ClonerError, CommitSha, DocsPath, GitClient, Library, LibraryIdentifier,
        LibraryName, MockCloner, MockDocStore, MockEmbedder, MockGitClient, MockParserRegistry,
        MockUnitOfWork, MockUnitOfWorkRepositories, MockWriter, Preset, PresetIdentifier,
        StalenessThresholds,
    };

    use crate::dto::AddLibraryInput;
    use crate::error::AddLibraryUseCaseError;
    use crate::use_case::add_library::{AddLibraryManualUseCase, AddLibraryUseCase};

    // ─────────────────────────────────────────────────────────────────────────
    // Test helpers
    // ─────────────────────────────────────────────────────────────────────────

    fn make_preset() -> Preset {
        Preset::new(
            PresetIdentifier::new("nextjs").unwrap(),
            LibraryName::new("Next.js").unwrap(),
            BaseUrl::new("https://github.com/vercel/next.js").unwrap(),
            "canary".to_string(),
            DocsPath::new("docs").unwrap(),
            BaseUrl::new("https://nextjs.org/docs").unwrap(),
            vec!["md".to_string(), "mdx".to_string()],
        )
    }

    struct MockPresetRegistryStub {
        preset: Option<Preset>,
        trusted_origins: Vec<String>,
    }

    impl MockPresetRegistryStub {
        fn with_preset(preset: Preset) -> Self {
            let origin = {
                let url = url::Url::parse(preset.repo.as_str()).unwrap();
                format!("{}://{}", url.scheme(), url.host_str().unwrap())
            };
            Self {
                preset: Some(preset),
                trusted_origins: vec![origin],
            }
        }

        fn empty() -> Self {
            Self {
                preset: None,
                trusted_origins: vec![],
            }
        }
    }

    impl polydocs_domain::PresetRegistry for MockPresetRegistryStub {
        fn get<'a>(&'a self, _name: &str) -> Option<&'a Preset> {
            self.preset.as_ref()
        }

        fn all(&self) -> Vec<&Preset> {
            self.preset.iter().collect()
        }

        fn is_trusted_origin(&self, url: &str) -> bool {
            let Ok(parsed) = url::Url::parse(url) else {
                return false;
            };
            let Some(host) = parsed.host_str() else {
                return false;
            };
            let origin = format!("{}://{}", parsed.scheme(), host);
            self.trusted_origins.contains(&origin)
        }
    }

    fn add_input_for_preset(preset_name: &str) -> AddLibraryInput {
        AddLibraryInput {
            library_identifier: None,
            preset_name: Some(preset_name.to_string()),
            url: None,
            branch: None,
            docs_path: None,
            base_url: None,
            version: None,
            extensions: None,
            no_embed: true,
        }
    }

    fn add_input_for_url(url: &str) -> AddLibraryInput {
        AddLibraryInput {
            library_identifier: None,
            preset_name: None,
            url: Some(url.to_string()),
            branch: Some("main".to_string()),
            docs_path: Some("docs".to_string()),
            base_url: Some(url.to_string()),
            version: None,
            extensions: Some(vec!["md".to_string()]),
            no_embed: true,
        }
    }

    fn make_existing_library(identifier: &str, repo: &str) -> Library {
        Library {
            identifier: LibraryIdentifier::new(identifier).unwrap(),
            name: LibraryName::new(identifier).unwrap(),
            repo: BaseUrl::new(repo).unwrap(),
            branch: "main".to_string(),
            docs_path: DocsPath::new("docs").unwrap(),
            base_url: BaseUrl::new(repo).unwrap(),
            last_synced_sha: None,
            last_synced_at: None,
            staleness_thresholds: StalenessThresholds::default(),
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // AddLibraryUseCase tests
    // ─────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn preset_not_found_returns_preset_not_found_error() {
        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(MockDocStore::new()),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::empty();
        let input = add_input_for_preset("unknown-preset");

        let result = use_case.execute(input, &preset_registry).await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::PresetNotFound { ref name }) if name == "unknown-preset"),
            "expected PresetNotFound, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn already_indexed_library_returns_already_exists_error() {
        let preset = make_preset();

        let mut read_doc_store = MockDocStore::new();
        let existing = make_existing_library("nextjs", "https://github.com/vercel/next.js");
        read_doc_store
            .expect_get_library()
            .returning(move |_| Ok(Some(existing.clone())));

        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(read_doc_store),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::with_preset(preset);
        let input = add_input_for_preset("nextjs");

        let result = use_case.execute(input, &preset_registry).await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::AlreadyExists { ref identifier }) if identifier == "nextjs"),
            "expected AlreadyExists, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn validation_error_when_preset_name_is_none() {
        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(MockDocStore::new()),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::empty();
        let input = AddLibraryInput {
            library_identifier: None,
            preset_name: None,
            url: Some("https://github.com/vercel/next.js".to_string()),
            branch: None,
            docs_path: None,
            base_url: None,
            version: None,
            extensions: None,
            no_embed: true,
        };

        let result = use_case.execute(input, &preset_registry).await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::Validation { .. })),
            "expected Validation error, got: {result:?}"
        );
    }

    // ─────────────────────────────────────────────────────────────────────────
    // AddLibraryManualUseCase tests
    // ─────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn untrusted_origin_in_ci_mode_returns_untrusted_origin_error() {
        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryManualUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(MockDocStore::new()),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::empty(); // no trusted origins
        let input = add_input_for_url("https://gitlab.com/some/project");

        let result = use_case.execute(input, &preset_registry, false, true).await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::UntrustedOrigin { .. })),
            "expected UntrustedOrigin, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn untrusted_origin_without_approval_returns_untrusted_origin_error() {
        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryManualUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(MockDocStore::new()),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::empty();
        let input = add_input_for_url("https://gitlab.com/some/project");

        // ci_mode = false but is_trusted = false → UntrustedOrigin
        let result = use_case
            .execute(input, &preset_registry, false, false)
            .await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::UntrustedOrigin { .. })),
            "expected UntrustedOrigin, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn missing_url_returns_validation_error() {
        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryManualUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(MockDocStore::new()),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::empty();
        let input = AddLibraryInput {
            library_identifier: None,
            preset_name: None,
            url: None,
            branch: None,
            docs_path: None,
            base_url: None,
            version: None,
            extensions: None,
            no_embed: true,
        };

        let result = use_case
            .execute(input, &preset_registry, false, false)
            .await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::Validation { .. })),
            "expected Validation error for missing URL, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn already_indexed_library_in_manual_mode_returns_already_exists_error() {
        let mut read_doc_store = MockDocStore::new();
        let existing = make_existing_library("project", "https://gitlab.com/some/project");
        read_doc_store
            .expect_get_library()
            .returning(move |_| Ok(Some(existing.clone())));

        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let use_case = AddLibraryManualUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(MockCloner::new()),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(read_doc_store),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        // Make the origin "trusted" by putting gitlab.com in trusted_origins.
        let mut preset_registry = MockPresetRegistryStub::empty();
        preset_registry
            .trusted_origins
            .push("https://gitlab.com".to_string());

        let input = add_input_for_url("https://gitlab.com/some/project");

        // is_trusted=true since the origin is in the registry
        let result = use_case.execute(input, &preset_registry, true, false).await;

        assert!(
            matches!(result, Err(AddLibraryUseCaseError::AlreadyExists { ref identifier }) if identifier == "project"),
            "expected AlreadyExists, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn clone_failure_propagates_as_clone_error() {
        let mut cloner = MockCloner::new();
        cloner.expect_clone_sparse().returning(|_, _, _, _| {
            Err(ClonerError::NotFound {
                url: "https://github.com/vercel/next.js".to_string(),
            })
        });

        let mut read_doc_store = MockDocStore::new();
        read_doc_store.expect_get_library().returning(|_| Ok(None));

        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let preset = make_preset();
        let preset_registry = MockPresetRegistryStub::with_preset(preset);

        let use_case = AddLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(cloner),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(read_doc_store),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let input = add_input_for_preset("nextjs");
        let result = use_case.execute(input, &preset_registry).await;

        assert!(
            matches!(
                result,
                Err(AddLibraryUseCaseError::Clone(ClonerError::NotFound { .. }))
            ),
            "expected Clone(NotFound), got: {result:?}"
        );
    }

    #[tokio::test]
    async fn successful_preset_add_with_empty_docs_dir_indexes_zero_documents() {
        let temp_dir = tempfile::TempDir::new().expect("create temp dir");
        // Create a clone destination with an empty docs/ subdirectory so
        // file collection returns nothing.
        let clone_dest = temp_dir.path().join("nextjs");
        std::fs::create_dir_all(clone_dest.join("docs")).expect("create docs dir");

        let mut cloner = MockCloner::new();
        cloner.expect_clone_sparse().returning(|_, _, _, _| {
            Ok(CommitSha::new("abc123def456abc123def456abc123def456abc1").unwrap())
        });

        let mut read_doc_store = MockDocStore::new();
        read_doc_store.expect_get_library().returning(|_| Ok(None));

        let parser_registry = MockParserRegistry::new(); // no parsers → no files parsed

        let mut uow_doc_store = MockDocStore::new();
        uow_doc_store.expect_upsert_library().returning(|_| Ok(()));

        let mut writer = MockWriter::new();
        writer.expect_write_documents().returning(|_, _| Ok(0));

        let repositories = MockUnitOfWorkRepositories::new(uow_doc_store, writer);
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let preset = make_preset();
        let preset_registry = MockPresetRegistryStub::with_preset(preset);

        let use_case = AddLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(cloner),
            Arc::new(parser_registry),
            Arc::new(MockEmbedder::new()),
            Arc::new(read_doc_store),
            temp_dir.path().to_path_buf(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let input = add_input_for_preset("nextjs");
        let result = use_case.execute(input, &preset_registry).await;

        assert!(result.is_ok(), "expected Ok, got: {result:?}");
        let output = result.unwrap();
        assert_eq!(output.library_identifier, "nextjs");
        assert_eq!(output.indexed_doc_count, 0);
        assert_eq!(
            output.skipped_file_count, 0,
            "an empty docs dir skips no files"
        );
    }

    #[tokio::test]
    async fn trusted_origin_with_interactive_approval_proceeds_past_trust_check() {
        // is_trusted = true but ci_mode = false and origin not in registry.
        // Should NOT return UntrustedOrigin — should proceed and fail on clone.
        let mut cloner = MockCloner::new();
        cloner.expect_clone_sparse().returning(|_, _, _, _| {
            Err(ClonerError::NotFound {
                url: "https://private.example.com/org/repo".to_string(),
            })
        });

        let repositories = MockUnitOfWorkRepositories::default();
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let mut read_doc_store = MockDocStore::new();
        read_doc_store.expect_get_library().returning(|_| Ok(None));

        let use_case = AddLibraryManualUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(cloner),
            Arc::new(MockParserRegistry::new()),
            Arc::new(MockEmbedder::new()),
            Arc::new(read_doc_store),
            std::env::temp_dir(),
            Arc::new(MockGitClient::new()) as Arc<dyn GitClient>,
        );

        let preset_registry = MockPresetRegistryStub::empty(); // not trusted in registry
        let input = AddLibraryInput {
            library_identifier: None,
            preset_name: None,
            url: Some("https://private.example.com/org/repo".to_string()),
            branch: Some("main".to_string()),
            docs_path: Some("docs".to_string()),
            base_url: Some("https://private.example.com/org/repo".to_string()),
            version: None,
            extensions: Some(vec!["md".to_string()]),
            no_embed: true,
        };

        // Interactive approval granted (is_trusted = true), ci_mode = false
        let result = use_case.execute(input, &preset_registry, true, false).await;

        // Should fail at the clone stage, not the trust check
        assert!(
            matches!(
                result,
                Err(AddLibraryUseCaseError::Clone(ClonerError::NotFound { .. }))
            ),
            "expected Clone error after trust bypass, got: {result:?}"
        );
    }
}
