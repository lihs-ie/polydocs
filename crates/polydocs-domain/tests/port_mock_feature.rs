#[cfg(feature = "mock")]
#[test]
fn mock_feature_exports_port_mocks() {
    use polydocs_domain::UnitOfWorkRepositories;

    let _vector_store = polydocs_domain::MockVectorStore::new();
    let _doc_store = polydocs_domain::MockDocStore::new();
    let _cloner = polydocs_domain::MockCloner::new();
    let _parser = polydocs_domain::MockParser::new();
    let _parser_registry = polydocs_domain::MockParserRegistry::new();
    let _chunker = polydocs_domain::MockChunker::new();
    let _embedder = polydocs_domain::MockEmbedder::new();
    let _writer = polydocs_domain::MockWriter::new();
    let _git_client = polydocs_domain::MockGitClient::new();
    let _preset_registry = polydocs_domain::MockPresetRegistry::new();
    let _unit_of_work = polydocs_domain::MockUnitOfWork::new();
    let repositories = polydocs_domain::MockUnitOfWorkRepositories::new(
        polydocs_domain::MockDocStore::new(),
        polydocs_domain::MockWriter::new(),
    );
    let _ = repositories.doc_store();
    let _ = repositories.writer();
}
