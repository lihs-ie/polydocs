use std::{collections::HashMap, sync::Arc};

use chrono::{TimeZone, Utc};
use polydocs_domain::{
    BaseUrl, BlameEntry, BlameLineInfo, ChunkContent, CommitSha, DocStore, DocStoreError, DocsPath,
    Document, DocumentIdentifier, FunctionSignature, Library, LibraryIdentifier, LibraryName,
    StalenessThresholds, Title, Url,
};
use polydocs_infrastructure::dal::{SqliteDocStore, connection::open_connection};
use rusqlite::params;
use tokio::sync::Mutex;

fn store() -> (tempfile::TempDir, SqliteDocStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");
    let store = SqliteDocStore::new(Arc::new(Mutex::new(conn)));
    (dir, store)
}

fn library(identifier: &str) -> Library {
    let mut library = Library::new(
        LibraryIdentifier::new(identifier).unwrap(),
        LibraryName::new(identifier).unwrap(),
        BaseUrl::new("https://github.com/vercel/next.js").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://nextjs.org/docs").unwrap(),
    );
    library.staleness_thresholds = StalenessThresholds::new(10, 20, 30).unwrap();
    library.description = Some("The React Framework for the Web.".to_string());
    library.keywords = vec![
        "react".to_string(),
        "ssr".to_string(),
        "framework".to_string(),
    ];
    library.update_synced_sha(
        CommitSha::new("abcdef0").unwrap(),
        Utc.with_ymd_and_hms(2026, 5, 28, 1, 2, 3).unwrap(),
    );
    library
}

fn document(library: &str, path: &str, chunk_index: u32, content: &str) -> Document {
    Document::new(
        DocumentIdentifier::from(1),
        LibraryIdentifier::new(library).unwrap(),
        DocsPath::new(path).unwrap(),
        chunk_index,
        Title::new("Routing").unwrap(),
        ChunkContent::new(content).unwrap(),
        Url::new("https://nextjs.org/docs/routing").unwrap(),
        10,
        20,
        Utc.with_ymd_and_hms(2026, 5, 27, 0, 0, 0).unwrap(),
        vec![FunctionSignature::new("fn route()").unwrap()],
        None,
    )
}

#[tokio::test]
async fn library_methods_round_trip_and_delete() {
    let (_dir, store) = store();
    let nextjs = library("nextjs");

    store.upsert_library(&nextjs).await.unwrap();

    let loaded = store
        .get_library(&LibraryIdentifier::new("nextjs").unwrap())
        .await
        .unwrap()
        .expect("library");
    assert_eq!(loaded.identifier.as_str(), "nextjs");
    assert_eq!(loaded.name.as_str(), "nextjs");
    assert_eq!(loaded.repo.as_str(), "https://github.com/vercel/next.js");
    assert_eq!(loaded.last_synced_sha.unwrap().as_str(), "abcdef0");
    assert_eq!(
        loaded.staleness_thresholds,
        StalenessThresholds::new(10, 20, 30).unwrap()
    );
    // Discovery metadata (findings #11/#19) round-trips through the DAL, with
    // keyword order preserved.
    assert_eq!(
        loaded.description.as_deref(),
        Some("The React Framework for the Web.")
    );
    assert_eq!(loaded.keywords, vec!["react", "ssr", "framework"]);
    let mut renamed = library("nextjs");
    renamed.name = LibraryName::new("Next.js").unwrap();
    store.upsert_library(&renamed).await.unwrap();
    let renamed = store
        .get_library(&LibraryIdentifier::new("nextjs").unwrap())
        .await
        .unwrap()
        .expect("renamed library");
    assert_eq!(renamed.name.as_str(), "Next.js");

    let libraries = store.list_libraries().await.unwrap();
    assert_eq!(libraries.len(), 1);
    assert_eq!(libraries[0].keywords, vec!["react", "ssr", "framework"]);

    store
        .delete_library(&LibraryIdentifier::new("nextjs").unwrap())
        .await
        .unwrap();
    assert!(
        store
            .get_library(&LibraryIdentifier::new("nextjs").unwrap())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn document_error_paths_and_vector_cleanup_are_classified() {
    let (dir, store) = store();
    let missing_library = store
        .upsert_document(&document("nextjs", "docs/missing.md", 0, "missing library"))
        .await
        .unwrap_err();
    assert!(matches!(missing_library, DocStoreError::Constraint(_)));

    store.upsert_library(&library("nextjs")).await.unwrap();
    let identifier = store
        .upsert_document(&document("nextjs", "docs/runtime.md", 0, "runtime docs"))
        .await
        .unwrap();
    let raw = open_connection(&dir.path().join("polydocs.db")).expect("raw connection");
    raw.execute(
        "INSERT INTO documents_vec (doc_id, embedding) VALUES (?1, ?2)",
        params![identifier.as_i64(), vec![0_u8; 384 * 4]],
    )
    .expect("seed vector");
    drop(raw);

    store
        .upsert_document(&document(
            "nextjs",
            "docs/runtime.md",
            0,
            "runtime docs changed",
        ))
        .await
        .unwrap();
    let raw = open_connection(&dir.path().join("polydocs.db")).expect("raw connection");
    let vec_count: i64 = raw
        .query_row(
            "SELECT count(*) FROM documents_vec WHERE doc_id = ?1",
            [identifier.as_i64()],
            |row| row.get(0),
        )
        .expect("vec count");
    assert_eq!(vec_count, 0);

    // A symbol-only query (":>") has no searchable tokens after sanitization,
    // so it degrades to an empty result set rather than an FTS5 parse error.
    assert!(store.fts5_search(":>", None, 10).await.unwrap().is_empty());
    assert!(
        store
            .fts5_search("runtime", None, 0)
            .await
            .unwrap()
            .is_empty()
    );
    let partial = store
        .fetch_documents(&[identifier, DocumentIdentifier::from(999)])
        .await
        .unwrap();
    assert_eq!(partial.len(), 1);
}

#[tokio::test]
async fn document_methods_upsert_fetch_search_and_delete_by_path() {
    let (_dir, store) = store();
    store.upsert_library(&library("nextjs")).await.unwrap();
    store.upsert_library(&library("react")).await.unwrap();

    let original = document(
        "nextjs",
        "docs/routing.md",
        0,
        "routing routing routing app router",
    );
    let first = store.upsert_document(&original).await.unwrap();
    let updated = Document::new(
        DocumentIdentifier::from(999),
        original.library.clone(),
        original.path.clone(),
        original.chunk_index,
        original.title.clone(),
        ChunkContent::new("routing updated runtime").unwrap(),
        original.url.clone(),
        original.line_start,
        original.line_end,
        original.last_updated,
        original.function_signatures.clone(),
        None,
    );
    let updated_identifier = store.upsert_document(&updated).await.unwrap();
    assert_eq!(updated_identifier, first);
    let second = store
        .upsert_document(&document(
            "nextjs",
            "docs/cache.md",
            0,
            "routing cache reference",
        ))
        .await
        .unwrap();
    let react = store
        .upsert_document(&document("react", "docs/router.md", 0, "routing in react"))
        .await
        .unwrap();

    let fetched = store.fetch_documents(&[second, first]).await.unwrap();
    assert_eq!(
        fetched
            .iter()
            .map(|document| document.identifier)
            .collect::<Vec<_>>(),
        vec![second, first]
    );
    assert_eq!(fetched[1].content.as_str(), "routing updated runtime");
    assert_eq!(fetched[0].function_signatures[0].as_str(), "fn route()");

    let all_results = store.fts5_search("routing", None, 10).await.unwrap();
    assert_eq!(all_results.len(), 3);
    assert_eq!(all_results[0].0, first);

    let filtered = store
        .fts5_search(
            "routing",
            Some(&LibraryIdentifier::new("nextjs").unwrap()),
            10,
        )
        .await
        .unwrap();
    assert_eq!(
        filtered.iter().map(|result| result.0).collect::<Vec<_>>(),
        vec![first, second]
    );
    assert!(!filtered.iter().any(|result| result.0 == react));

    store
        .delete_by_path(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &DocsPath::new("docs/routing.md").unwrap(),
        )
        .await
        .unwrap();
    let after_delete = store.fts5_search("router", None, 10).await.unwrap();
    assert!(!after_delete.iter().any(|result| result.0 == first));
}

#[tokio::test]
async fn document_round_trips_code_snippet_language_and_is_code() {
    // Snippet-centric retrieval (V009): a code snippet Document must persist its
    // `language` and `is_code` flag and restore them verbatim on fetch, while a
    // prose Document round-trips as language=None / is_code=false.
    let (_dir, store) = store();
    store.upsert_library(&library("nextjs")).await.unwrap();

    let mut snippet = document("nextjs", "docs/snippet.md", 0, "fn main() {}");
    snippet.language = Some("rust".to_string());
    snippet.is_code = true;
    let snippet_id = store.upsert_document(&snippet).await.unwrap();

    let prose = document("nextjs", "docs/snippet.md", 1, "Some prose about routing.");
    let prose_id = store.upsert_document(&prose).await.unwrap();

    let fetched = store
        .fetch_documents(&[snippet_id, prose_id])
        .await
        .unwrap();
    assert_eq!(fetched.len(), 2);

    let fetched_snippet = &fetched[0];
    assert_eq!(fetched_snippet.language.as_deref(), Some("rust"));
    assert!(fetched_snippet.is_code);

    let fetched_prose = &fetched[1];
    assert_eq!(fetched_prose.language, None);
    assert!(!fetched_prose.is_code);

    // An upsert that flips the snippet back to prose must overwrite the persisted
    // metadata, exercising the ON CONFLICT update of `language`/`is_code`.
    let mut downgraded = document("nextjs", "docs/snippet.md", 0, "fn main() {}");
    downgraded.language = None;
    downgraded.is_code = false;
    let downgraded_id = store.upsert_document(&downgraded).await.unwrap();
    assert_eq!(downgraded_id, snippet_id);
    let refetched = store.fetch_documents(&[snippet_id]).await.unwrap();
    assert_eq!(refetched[0].language, None);
    assert!(!refetched[0].is_code);
}

#[tokio::test]
async fn fts5_search_treats_symbol_query_as_phrase_without_error() {
    let (_dir, store) = store();
    store.upsert_library(&library("nextjs")).await.unwrap();
    store
        .upsert_document(&document(
            "nextjs",
            "docs/runtime.md",
            0,
            "Bun serve runtime",
        ))
        .await
        .unwrap();

    // "Bun.serve" must not raise an FTS5 syntax error: the `.` is sanitized away
    // and the query is matched as the phrase "Bun serve", which the indexed
    // content contains.
    let results = store.fts5_search("Bun.serve", None, 10).await.unwrap();
    assert_eq!(results.len(), 1);
}

#[tokio::test]
async fn fts5_search_matches_function_signature_identifier_absent_from_prose() {
    // Finding #4: function signatures are stored on the chunk and returned by
    // search/read, but a keyword search for an exact function name must also hit
    // a chunk even when that name appears ONLY in the extracted signature and
    // never in the prose content. This guards the keyword-search parity gap that
    // existed while function_signatures was outside the FTS index.
    let (_dir, store) = store();
    store.upsert_library(&library("nextjs")).await.unwrap();

    let document = Document::new(
        DocumentIdentifier::from(1),
        LibraryIdentifier::new("nextjs").unwrap(),
        DocsPath::new("docs/concurrency.md").unwrap(),
        0,
        Title::new("Concurrency").unwrap(),
        // Prose deliberately omits the identifier `spawn_blocking`.
        ChunkContent::new("Run heavy work off the async executor.").unwrap(),
        Url::new("https://nextjs.org/docs/concurrency").unwrap(),
        10,
        20,
        Utc.with_ymd_and_hms(2026, 5, 27, 0, 0, 0).unwrap(),
        vec![FunctionSignature::new("fn spawn_blocking(work: F) -> JoinHandle<R>").unwrap()],
        None,
    );
    let identifier = store.upsert_document(&document).await.unwrap();

    // A keyword search for the identifier that lives only in the signature must
    // return the chunk.
    let results = store.fts5_search("spawn_blocking", None, 10).await.unwrap();
    assert_eq!(
        results.iter().map(|result| result.0).collect::<Vec<_>>(),
        vec![identifier],
        "keyword search for a signature-only identifier must hit the chunk"
    );

    // Updating the content (signature unchanged) must keep the signature
    // searchable: this exercises the AFTER UPDATE trigger's delete/insert pair so
    // the FTS index stays balanced.
    let renamed = Document::new(
        DocumentIdentifier::from(identifier.as_i64()),
        document.library.clone(),
        document.path.clone(),
        document.chunk_index,
        document.title.clone(),
        ChunkContent::new("Updated prose, still no identifier here.").unwrap(),
        document.url.clone(),
        document.line_start,
        document.line_end,
        document.last_updated,
        document.function_signatures.clone(),
        None,
    );
    store.upsert_document(&renamed).await.unwrap();
    let after_update = store.fts5_search("spawn_blocking", None, 10).await.unwrap();
    assert_eq!(
        after_update
            .iter()
            .map(|result| result.0)
            .collect::<Vec<_>>(),
        vec![identifier],
        "signature must remain searchable after a content-only update"
    );

    // Deleting the chunk must remove the signature tokens from the FTS index.
    store
        .delete_by_path(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &DocsPath::new("docs/concurrency.md").unwrap(),
        )
        .await
        .unwrap();
    let after_delete = store.fts5_search("spawn_blocking", None, 10).await.unwrap();
    assert!(
        after_delete.is_empty(),
        "signature tokens must be purged when the chunk is deleted"
    );
}

#[tokio::test]
async fn blame_cache_methods_round_trip_and_gc_old_commits() {
    let (_dir, store) = store();
    store.upsert_library(&library("nextjs")).await.unwrap();

    let mut lines = HashMap::new();
    lines.insert(
        12,
        BlameLineInfo::new(
            CommitSha::new("abcdef0").unwrap(),
            Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        ),
    );
    let entry = BlameEntry::new(
        LibraryIdentifier::new("nextjs").unwrap(),
        DocsPath::new("docs/routing.md").unwrap(),
        CommitSha::new("abcdef0").unwrap(),
        lines.clone(),
        Utc.with_ymd_and_hms(2026, 5, 28, 0, 0, 0).unwrap(),
    );
    store.upsert_blame_entry(&entry).await.unwrap();

    let loaded = store
        .get_blame_entry(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &DocsPath::new("docs/routing.md").unwrap(),
            &CommitSha::new("abcdef0").unwrap(),
        )
        .await
        .unwrap()
        .expect("blame entry");
    assert_eq!(loaded.blame_lines, lines);

    let old = BlameEntry::new(
        LibraryIdentifier::new("nextjs").unwrap(),
        DocsPath::new("docs/routing.md").unwrap(),
        CommitSha::new("1234567").unwrap(),
        HashMap::new(),
        Utc.with_ymd_and_hms(2026, 5, 28, 0, 0, 0).unwrap(),
    );
    store.upsert_blame_entry(&old).await.unwrap();
    store.upsert_library(&library("react")).await.unwrap();
    let other_path = BlameEntry::new(
        LibraryIdentifier::new("nextjs").unwrap(),
        DocsPath::new("docs/other.md").unwrap(),
        CommitSha::new("1234567").unwrap(),
        HashMap::new(),
        Utc.with_ymd_and_hms(2026, 5, 28, 0, 0, 0).unwrap(),
    );
    let other_library = BlameEntry::new(
        LibraryIdentifier::new("react").unwrap(),
        DocsPath::new("docs/routing.md").unwrap(),
        CommitSha::new("1234567").unwrap(),
        HashMap::new(),
        Utc.with_ymd_and_hms(2026, 5, 28, 0, 0, 0).unwrap(),
    );
    store.upsert_blame_entry(&other_path).await.unwrap();
    store.upsert_blame_entry(&other_library).await.unwrap();

    let deleted = store
        .gc_blame_cache(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &DocsPath::new("docs/routing.md").unwrap(),
            &CommitSha::new("abcdef0").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(
        store
            .get_blame_entry(
                &LibraryIdentifier::new("nextjs").unwrap(),
                &DocsPath::new("docs/routing.md").unwrap(),
                &CommitSha::new("1234567").unwrap(),
            )
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get_blame_entry(
                &LibraryIdentifier::new("nextjs").unwrap(),
                &DocsPath::new("docs/other.md").unwrap(),
                &CommitSha::new("1234567").unwrap(),
            )
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .get_blame_entry(
                &LibraryIdentifier::new("react").unwrap(),
                &DocsPath::new("docs/routing.md").unwrap(),
                &CommitSha::new("1234567").unwrap(),
            )
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn get_document_by_coords_resolves_existing_and_misses() {
    let (_dir, store) = store();
    store.upsert_library(&library("nextjs")).await.unwrap();

    let identifier = store
        .upsert_document(&document(
            "nextjs",
            "docs/routing.md",
            2,
            "routing chunk two",
        ))
        .await
        .unwrap();

    // Exact (library, path, chunk_index) coordinates resolve via the
    // uq_documents_chunk unique-index seek.
    assert_eq!(
        store
            .get_document_by_coords(
                &LibraryIdentifier::new("nextjs").unwrap(),
                &DocsPath::new("docs/routing.md").unwrap(),
                2,
            )
            .await
            .unwrap(),
        Some(identifier)
    );

    // A non-existent chunk_index for an existing path is an absence, not an error.
    assert_eq!(
        store
            .get_document_by_coords(
                &LibraryIdentifier::new("nextjs").unwrap(),
                &DocsPath::new("docs/routing.md").unwrap(),
                99,
            )
            .await
            .unwrap(),
        None
    );

    // A non-existent path returns None as well.
    assert_eq!(
        store
            .get_document_by_coords(
                &LibraryIdentifier::new("nextjs").unwrap(),
                &DocsPath::new("docs/does-not-exist.md").unwrap(),
                0,
            )
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn update_library_freshness_persists_and_round_trips() {
    let (_dir, store) = store();
    let identifier = LibraryIdentifier::new("nextjs").unwrap();

    let mut nextjs = library("nextjs");
    // Pin the synced sha to a known value so we can assert the freshness update
    // leaves last_synced_sha untouched.
    nextjs.update_synced_sha(CommitSha::new("abcdef1").unwrap(), Utc::now());
    store.upsert_library(&nextjs).await.unwrap();

    store
        .update_library_freshness(
            &identifier,
            5,
            &CommitSha::new("fedcba2").unwrap(),
            Utc::now(),
        )
        .await
        .unwrap();

    let loaded = store.get_library(&identifier).await.unwrap().unwrap();
    assert_eq!(loaded.commits_behind, 5);
    assert_eq!(
        loaded.origin_head_sha,
        Some(CommitSha::new("fedcba2").unwrap())
    );
    assert!(loaded.checked_at.is_some());
    // The remote freshness check must not rewrite the indexed (synced) commit.
    assert_eq!(
        loaded.last_synced_sha,
        Some(CommitSha::new("abcdef1").unwrap())
    );
}
