//! Unit tests for `AddLibraryUseCase` and `AddLibraryManualUseCase`.
//!
//! Uses mockall-generated mocks from `polydocs-domain` (feature = "mock").
//! All tests are synchronous-free and use `tokio::test` for async.

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use polydocs_domain::{
        BaseUrl, BlameEntry, BlameLineInfo, ChunkContent, Chunker, ChunkingService, ClonerError,
        CommitSha, DocsPath, GitClient, GitClientError, Library, LibraryIdentifier, LibraryName,
        MockCloner, MockDocStore, MockEmbedder, MockGitClient, MockParserRegistry, MockUnitOfWork,
        MockUnitOfWorkRepositories, MockWriter, ParsedDocument, Parser, ParserError,
        ParserRegistry, Preset, PresetIdentifier, StalenessThresholds, Title,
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
            None,
            vec![],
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

        fn nearest<'a>(&'a self, name: &str, n: usize) -> Vec<&'a str> {
            // Suggest the held preset's identifier when it is a close match,
            // mirroring the production Jaro-Winkler >= 0.8 contract closely
            // enough for the use-case-level assertions.
            self.preset
                .as_ref()
                .map(|preset| preset.identifier.as_str())
                .filter(|identifier| strsim::jaro_winkler(name, identifier) >= 0.8)
                .into_iter()
                .take(n)
                .collect()
        }
    }

    /// `PresetRegistry` whose `get` always misses but whose `nearest`
    /// suggests its single held identifier when it is a close fuzzy match.
    /// Used to exercise the PresetNotFound "did you mean" path.
    struct SuggestingPresetRegistry {
        identifier: String,
    }

    impl polydocs_domain::PresetRegistry for SuggestingPresetRegistry {
        fn get<'a>(&'a self, _name: &str) -> Option<&'a Preset> {
            None
        }

        fn all(&self) -> Vec<&Preset> {
            Vec::new()
        }

        fn is_trusted_origin(&self, _url: &str) -> bool {
            false
        }

        fn nearest<'a>(&'a self, name: &str, n: usize) -> Vec<&'a str> {
            std::iter::once(self.identifier.as_str())
                .filter(|identifier| strsim::jaro_winkler(name, identifier) >= 0.8)
                .take(n)
                .collect()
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
            origin_head_sha: None,
            commits_behind: 0,
            checked_at: None,
            staleness_thresholds: StalenessThresholds::default(),
            description: None,
            keywords: Vec::new(),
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
            matches!(result, Err(AddLibraryUseCaseError::PresetNotFound { ref name, .. }) if name == "unknown-preset"),
            "expected PresetNotFound, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn preset_not_found_populates_did_you_mean_suggestions() {
        // A typo'd preset name must surface a "did you mean" suggestion derived
        // from PresetRegistry::nearest in the PresetNotFound error.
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

        // `get` returns None (so the lookup misses) but the registry can still
        // suggest a near-miss preset identifier through `nearest`.
        let preset_registry = SuggestingPresetRegistry {
            identifier: "nextjs".to_string(),
        };
        let input = add_input_for_preset("nextjss");

        let result = use_case.execute(input, &preset_registry).await;

        match result {
            Err(AddLibraryUseCaseError::PresetNotFound { name, suggestions }) => {
                assert_eq!(name, "nextjss");
                assert_eq!(
                    suggestions,
                    vec!["nextjs".to_string()],
                    "PresetNotFound must carry the nearest suggestion"
                );
            }
            other => panic!("expected PresetNotFound with suggestions, got: {other:?}"),
        }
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
        // The library row is now upserted on the read store BEFORE blame (Stage
        // 3.4), outside the Stage 5 UoW, so the blame_cache FK target exists.
        read_doc_store.expect_upsert_library().returning(|_| Ok(()));

        let parser_registry = MockParserRegistry::new(); // no parsers → no files parsed

        // Stage 5 UoW no longer upserts the library; it only writes documents.
        let uow_doc_store = MockDocStore::new();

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

    // ─────────────────────────────────────────────────────────────────────────
    // Blame-before-write ordering (blame_cache FK target must already exist)
    // ─────────────────────────────────────────────────────────────────────────

    /// Shared, ordered event log written by both the `DocStore` (read store) and
    /// the `GitClient`. Used to assert that `upsert_library` happens BEFORE the
    /// first `blame` interaction, so the `blame_cache.library -> libraries(name)`
    /// foreign key target exists when the blame path persists a cache row.
    type OrderLog = Arc<Mutex<Vec<&'static str>>>;

    /// `Parser` stub producing one heading section of prose so the real
    /// `ChunkingService` yields a non-empty `chunks_per_file`, which is the only
    /// case that triggers the Stage 3.5 blame loop.
    struct ProseParser;

    #[async_trait]
    impl Parser for ProseParser {
        async fn parse(
            &self,
            _content: &str,
            _path: &DocsPath,
        ) -> Result<ParsedDocument, ParserError> {
            Ok(ParsedDocument {
                title: Some("Guide".to_string()),
                headings: vec!["Guide".to_string()],
                plain_text: "# Guide\n\nSome real prose content for chunking.".to_string(),
                code_blocks: vec![],
                function_signatures: vec![],
            })
        }

        fn supported_extension(&self) -> &str {
            "md"
        }
    }

    struct ProseRegistry {
        parser: ProseParser,
    }

    impl ParserRegistry for ProseRegistry {
        fn get_parser<'a>(&'a self, extension: &str) -> Option<&'a dyn Parser> {
            (extension == "md").then_some(&self.parser as &dyn Parser)
        }

        fn supported_extensions(&self) -> Vec<&'static str> {
            vec!["md"]
        }
    }

    /// `GitClient` that records the first `blame` call into the shared order log
    /// and returns a single blame line. Mirrors the FK hazard: the real
    /// `Git2GitClient::blame` would `upsert_blame_entry` here, hitting the
    /// `blame_cache.library` FK.
    struct RecordingGitClient {
        log: OrderLog,
    }

    #[async_trait]
    impl GitClient for RecordingGitClient {
        async fn blame(
            &self,
            _repo_path: &Path,
            library: &LibraryIdentifier,
            file_path: &DocsPath,
        ) -> Result<BlameEntry, GitClientError> {
            self.log.lock().unwrap().push("blame");
            let sha = CommitSha::new("abcdef0").unwrap();
            let mut blame_lines = std::collections::HashMap::new();
            blame_lines.insert(1u32, BlameLineInfo::new(sha.clone(), chrono::Utc::now()));
            Ok(BlameEntry::new(
                library.clone(),
                file_path.clone(),
                sha,
                blame_lines,
                chrono::Utc::now(),
            ))
        }

        async fn log_commits_behind(
            &self,
            _repo_path: &Path,
            _from_sha: &CommitSha,
            _to_sha: &CommitSha,
            _docs_path: &DocsPath,
        ) -> Result<u64, GitClientError> {
            Ok(0)
        }
    }

    /// Asserts that the surviving prose file is chunkable (guards the fixture):
    /// without a chunk, Stage 3.5 blame never runs and the test would vacuously
    /// pass.
    #[test]
    fn prose_fixture_yields_at_least_one_chunk() {
        let parsed = ParsedDocument {
            title: Some("Guide".to_string()),
            headings: vec!["Guide".to_string()],
            plain_text: "# Guide\n\nSome real prose content for chunking.".to_string(),
            code_blocks: vec![],
            function_signatures: vec![],
        };
        let chunks = <ChunkingService as Chunker>::chunk(
            &ChunkingService::default(),
            &parsed,
            &DocsPath::new("guide.md").unwrap(),
        )
        .unwrap();
        assert!(
            !chunks.is_empty(),
            "fixture must produce a chunk so blame runs"
        );
        // Title is exercised to keep the import meaningful and document intent.
        let _ = Title::new("Guide").unwrap();
        let _ = ChunkContent::new("Some real prose content.").unwrap();
    }

    #[tokio::test]
    async fn library_is_upserted_before_blame_runs() {
        // Regression guard for the blame_cache FK violation: the library row
        // (the FK target of blame_cache.library) MUST be persisted before the
        // Stage 3.5 blame loop, which the blame path uses to write blame_cache.
        let log: OrderLog = Arc::new(Mutex::new(Vec::new()));

        let temp_dir = tempfile::TempDir::new().expect("create temp dir");
        let clone_dest = temp_dir.path().join("nextjs");
        let docs_dir = clone_dest.join("docs");
        std::fs::create_dir_all(&docs_dir).expect("create docs dir");
        std::fs::write(docs_dir.join("guide.md"), b"# Guide\n\nProse.\n").expect("write guide.md");

        let mut cloner = MockCloner::new();
        cloner.expect_clone_sparse().returning(|_, _, _, _| {
            Ok(CommitSha::new("abc123def456abc123def456abc123def456abc1").unwrap())
        });

        // The read-side DocStore: get_library => None, and upsert_library records
        // its call into the shared log. This is the call the fix moves OUT of the
        // Stage 5 UoW and BEFORE Stage 3.5 blame.
        let mut read_doc_store = MockDocStore::new();
        read_doc_store.expect_get_library().returning(|_| Ok(None));
        let upsert_log = Arc::clone(&log);
        read_doc_store.expect_upsert_library().returning(move |_| {
            upsert_log.lock().unwrap().push("upsert_library");
            Ok(())
        });

        // Stage 5 UoW: only write_documents now (no upsert_library inside it).
        let mut uow_doc_store = MockDocStore::new();
        uow_doc_store
            .expect_upsert_library()
            .never()
            .returning(|_| Ok(()));
        let mut writer = MockWriter::new();
        writer.expect_write_documents().returning(|_, _| Ok(1));
        let repositories = MockUnitOfWorkRepositories::new(uow_doc_store, writer);
        let unit_of_work = MockUnitOfWork::with_repositories(repositories);

        let registry = ProseRegistry {
            parser: ProseParser,
        };
        let git_client: Arc<dyn GitClient> = Arc::new(RecordingGitClient {
            log: Arc::clone(&log),
        });

        let use_case = AddLibraryUseCase::new(
            Arc::new(unit_of_work),
            Arc::new(cloner),
            Arc::new(registry),
            Arc::new(MockEmbedder::new()),
            Arc::new(read_doc_store),
            temp_dir.path().to_path_buf(),
            git_client,
        );

        let preset = make_preset();
        let preset_registry = MockPresetRegistryStub::with_preset(preset);
        let input = add_input_for_preset("nextjs");

        let result = use_case.execute(input, &preset_registry).await;
        assert!(result.is_ok(), "expected Ok, got: {result:?}");

        let events = log.lock().unwrap().clone();
        let upsert_position = events
            .iter()
            .position(|event| *event == "upsert_library")
            .expect("upsert_library must be recorded on the read store before the UoW");
        let blame_position = events
            .iter()
            .position(|event| *event == "blame")
            .expect("blame must be recorded (fixture must yield a chunk)");
        assert!(
            upsert_position < blame_position,
            "library must be upserted BEFORE blame runs so the blame_cache FK \
             target exists; got event order: {events:?}"
        );
    }
}
