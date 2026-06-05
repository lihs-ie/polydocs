use std::collections::HashMap;

use chrono::{TimeZone, Utc};
use polydocs_domain::{
    BaseUrl, BlameEntry, BlameLineInfo, Chunk, ChunkContent, CommitSha, DocsPath, Document,
    DocumentIdentifier, FunctionSignature, Library, LibraryIdentifier, LibraryName,
    PresetIdentifier, StalenessThresholds, Title, Url,
};

fn test_library_identifier() -> LibraryIdentifier {
    LibraryIdentifier::new("rust-book").unwrap()
}

fn test_library_name() -> LibraryName {
    LibraryName::new("Rust Book").unwrap()
}

fn test_base_url() -> BaseUrl {
    BaseUrl::new("https://example.com").unwrap()
}

fn test_docs_path() -> DocsPath {
    DocsPath::new("src/doc").unwrap()
}

#[test]
fn library_new_sets_sync_defaults_and_update_replaces_them() {
    let mut library = Library::new(
        test_library_identifier(),
        test_library_name(),
        test_base_url(),
        "main".to_string(),
        test_docs_path(),
        BaseUrl::new("https://docs.example.com").unwrap(),
    );

    assert_eq!(library.identifier.as_str(), "rust-book");
    assert_eq!(library.name.as_str(), "Rust Book");
    assert_eq!(library.branch, "main");
    assert_eq!(library.last_synced_sha, None);
    assert_eq!(library.last_synced_at, None);
    assert_eq!(library.origin_head_sha, None);
    assert_eq!(library.commits_behind, 0);
    assert_eq!(library.checked_at, None);
    assert_eq!(library.staleness_thresholds, StalenessThresholds::default());

    let first_sha = CommitSha::new("abcdef1").unwrap();
    let first_synced_at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
    library.update_synced_sha(first_sha.clone(), first_synced_at);
    assert_eq!(library.last_synced_sha, Some(first_sha.clone()));
    assert_eq!(library.last_synced_at, Some(first_synced_at));
    // update_synced_sha records the library as current as of the sync.
    assert_eq!(library.origin_head_sha, Some(first_sha.clone()));
    assert_eq!(library.commits_behind, 0);
    assert_eq!(library.checked_at, Some(first_synced_at));

    let second_sha = CommitSha::new("1234567").unwrap();
    let second_synced_at = Utc.with_ymd_and_hms(2026, 2, 3, 4, 5, 6).unwrap();
    library.update_synced_sha(second_sha.clone(), second_synced_at);
    assert_eq!(library.last_synced_sha, Some(second_sha));
    assert_eq!(library.last_synced_at, Some(second_synced_at));
}

#[test]
fn document_new_keeps_entity_references_and_metadata() {
    let library = test_library_identifier();
    let last_updated = Utc.with_ymd_and_hms(2026, 3, 4, 5, 6, 7).unwrap();
    let signatures = vec![FunctionSignature::new("fn search(query: &str)").unwrap()];

    let document = Document::new(
        DocumentIdentifier::from(42),
        library.clone(),
        DocsPath::new("src/search.md").unwrap(),
        3,
        Title::new("Search").unwrap(),
        ChunkContent::new("Search API details").unwrap(),
        Url::new("https://docs.example.com/search").unwrap(),
        10,
        20,
        last_updated,
        signatures.clone(),
        None,
    );

    assert_eq!(document.identifier.as_i64(), 42);
    assert_eq!(document.library, library);
    assert_eq!(document.path.as_str(), "src/search.md");
    assert_eq!(document.chunk_index, 3);
    assert_eq!(document.title.as_str(), "Search");
    assert_eq!(document.content.as_str(), "Search API details");
    assert_eq!(document.url.as_str(), "https://docs.example.com/search");
    assert_eq!(document.line_start, 10);
    assert_eq!(document.line_end, 20);
    assert_eq!(document.last_updated, last_updated);
    assert_eq!(document.function_signatures, signatures);
    assert_eq!(document.embedding, None);
}

#[test]
fn chunk_new_keeps_chunk_metadata() {
    let signatures = vec![FunctionSignature::new("fn parse(input: &str)").unwrap()];

    let chunk = Chunk::new(
        7,
        ChunkContent::new("Parser docs").unwrap(),
        30,
        40,
        Title::new("Parser").unwrap(),
        signatures.clone(),
        None,
        false,
    );

    assert_eq!(chunk.chunk_index, 7);
    assert_eq!(chunk.content.as_str(), "Parser docs");
    assert_eq!(chunk.line_start, 30);
    assert_eq!(chunk.line_end, 40);
    assert_eq!(chunk.title.as_str(), "Parser");
    assert_eq!(chunk.function_signatures, signatures);
}

#[test]
fn blame_entry_new_keeps_composite_identity_and_lines() {
    let author_time = Utc.with_ymd_and_hms(2026, 4, 5, 6, 7, 8).unwrap();
    let line_info = BlameLineInfo::new(CommitSha::new("abcdef1").unwrap(), author_time);
    let mut blame_lines = HashMap::new();
    blame_lines.insert(12, line_info.clone());
    let cached_at = Utc.with_ymd_and_hms(2026, 5, 6, 7, 8, 9).unwrap();

    let entry = BlameEntry::new(
        test_library_identifier(),
        DocsPath::new("src/lib.rs").unwrap(),
        CommitSha::new("1234567").unwrap(),
        blame_lines.clone(),
        cached_at,
    );

    assert_eq!(entry.library.as_str(), "rust-book");
    assert_eq!(entry.file_path.as_str(), "src/lib.rs");
    assert_eq!(entry.commit_sha.as_str(), "1234567");
    assert_eq!(entry.blame_lines, blame_lines);
    assert_eq!(entry.cached_at, cached_at);
    assert_eq!(entry.blame_lines.get(&12), Some(&line_info));
}

#[test]
fn preset_new_keeps_repository_fields_and_extensions() {
    let preset = polydocs_domain::Preset::new(
        PresetIdentifier::new("rust-book").unwrap(),
        test_library_name(),
        test_base_url(),
        "main".to_string(),
        test_docs_path(),
        BaseUrl::new("https://docs.example.com").unwrap(),
        vec!["md".to_string(), "mdx".to_string()],
        Some("The Rust Programming Language book.".to_string()),
        vec!["rust".to_string(), "language".to_string()],
    );

    assert_eq!(preset.identifier.as_str(), "rust-book");
    assert_eq!(preset.name.as_str(), "Rust Book");
    assert_eq!(preset.repo.as_str(), "https://example.com");
    assert_eq!(preset.branch, "main");
    assert_eq!(preset.docs_path.as_str(), "src/doc");
    assert_eq!(preset.base_url.as_str(), "https://docs.example.com");
    assert_eq!(preset.extensions, vec!["md".to_string(), "mdx".to_string()]);
    assert_eq!(
        preset.description.as_deref(),
        Some("The Rust Programming Language book.")
    );
    assert_eq!(
        preset.keywords,
        vec!["rust".to_string(), "language".to_string()]
    );
}
