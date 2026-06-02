//! End-to-end verification that every supported document format is searchable.
//!
//! For each of the five v1 formats (md/mdx/rst/adoc/lhs) this drives the real
//! pipeline: parse (DefaultParserRegistry) -> chunk (ChunkingService) -> store
//! (SqliteWriter into SQLite) -> FTS5 keyword search (SqliteDocStore). A unique
//! token embedded in each sample is then retrieved by search, proving the format
//! is actually indexable and queryable through the tool's core engine.
//!
//! The `.adoc` case shells out to the `asciidoctor` binary; it is `#[ignore]`d so
//! CI without that binary stays green. Run it with the binary on PATH.

use std::sync::Arc;

use chrono::Utc;
use polydocs_domain::{
    BaseUrl, Chunker, ChunkingService, DocStore, DocsPath, Document, DocumentIdentifier, Library,
    LibraryIdentifier, LibraryName, ParserRegistry, Url, Writer,
};
use polydocs_infrastructure::dal::connection::open_connection;
use polydocs_infrastructure::dal::{SqliteDocStore, SqliteWriter};
use polydocs_infrastructure::parsers::DefaultParserRegistry;
use tokio::sync::Mutex;

fn setup() -> (tempfile::TempDir, Arc<Mutex<rusqlite::Connection>>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = open_connection(&dir.path().join("polydocs.db")).expect("open_connection");
    (dir, Arc::new(Mutex::new(conn)))
}

fn make_library(id: &str) -> Library {
    Library::new(
        LibraryIdentifier::new(id).unwrap(),
        LibraryName::new(id).unwrap(),
        BaseUrl::new("https://github.com/owner/repo").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://example.com/docs").unwrap(),
    )
}

/// Runs the full parse -> chunk -> store -> FTS5-search pipeline for one format
/// and asserts the unique token retrieves a document whose content holds it.
async fn assert_format_searchable(extension: &str, content: &str, token: &str, filename: &str) {
    let (_dir, connection) = setup();
    let store = SqliteDocStore::new(connection.clone());
    let library = make_library("testlib");
    store.upsert_library(&library).await.unwrap();
    let lib_id = LibraryIdentifier::new("testlib").unwrap();

    // 1. parse via the real registry dispatch (same path the indexer uses)
    let registry = DefaultParserRegistry::new();
    let parser = registry
        .get_parser(extension)
        .unwrap_or_else(|| panic!("{extension}: registry must return a parser"));
    let path = DocsPath::new(filename).unwrap();
    let parsed = parser
        .parse(content, &path)
        .await
        .unwrap_or_else(|error| panic!("{extension}: parse failed: {error:?}"));
    assert!(
        parsed.plain_text.to_lowercase().contains(token),
        "{extension}: parsed plain_text must retain the token, got: {:?}",
        parsed.plain_text
    );

    // 2. chunk
    let chunks =
        <ChunkingService as Chunker>::chunk(&ChunkingService::default(), &parsed, &path).unwrap();
    assert!(!chunks.is_empty(), "{extension}: chunks must be non-empty");

    // 3. build documents (no embedding) and store
    let documents: Vec<Document> = chunks
        .iter()
        .map(|chunk| {
            Document::new(
                DocumentIdentifier::from(1_i64),
                lib_id.clone(),
                path.clone(),
                chunk.chunk_index,
                chunk.title.clone(),
                chunk.content.clone(),
                Url::new("https://example.com/docs/sample").unwrap(),
                chunk.line_start,
                chunk.line_end,
                Utc::now(),
                chunk.function_signatures.clone(),
                None,
            )
        })
        .collect();
    let writer = SqliteWriter::new(connection.clone());
    let written = writer.write_documents(&lib_id, &documents).await.unwrap();
    assert_eq!(
        written,
        documents.len() as u64,
        "{extension}: all chunks stored"
    );

    // 4. FTS5 keyword search for the unique token
    let results = store.fts5_search(token, Some(&lib_id), 10).await.unwrap();
    assert!(
        !results.is_empty(),
        "{extension}: FTS5 search for {token:?} must return at least one hit"
    );

    // 5. fetch the matched documents and confirm the token is in the content
    let ids: Vec<DocumentIdentifier> = results.iter().map(|(id, _)| *id).collect();
    let fetched = store.fetch_documents(&ids).await.unwrap();
    assert!(
        fetched
            .iter()
            .any(|doc| doc.content.as_str().to_lowercase().contains(token)),
        "{extension}: a fetched document must contain {token:?}"
    );
}

#[tokio::test]
async fn md_is_indexable_and_searchable() {
    let content = "# Routing Guide\n\nThe token zqmarkdowntoken describes routing behaviour.\n\n```rust\nfn demo() {}\n```\n";
    assert_format_searchable("md", content, "zqmarkdowntoken", "docs/routing.md").await;
}

#[tokio::test]
async fn mdx_is_indexable_and_searchable() {
    let content = "# Components\n\nThe token zqmdxtoken appears in MDX prose before any JSX.\n\n<Note>hello</Note>\n";
    assert_format_searchable("mdx", content, "zqmdxtoken", "docs/components.mdx").await;
}

#[tokio::test]
async fn rst_is_indexable_and_searchable() {
    let content = "Configuration\n=============\n\nThe token zqrsttoken appears in this reStructuredText body.\n";
    assert_format_searchable("rst", content, "zqrsttoken", "docs/config.rst").await;
}

#[tokio::test]
async fn lhs_is_indexable_and_searchable() {
    let content = "Literate Module\n\nThe token zqlhstoken appears in literate Haskell prose.\n\n> demo :: Int\n> demo = 1\n";
    assert_format_searchable("lhs", content, "zqlhstoken", "docs/module.lhs").await;
}

#[tokio::test]
#[ignore = "requires asciidoctor binary on PATH"]
async fn adoc_is_indexable_and_searchable() {
    let content = "= API Reference\n\nThe token zqadoctoken appears in this AsciiDoc body.\n\n[source,rust]\n----\nfn demo() {}\n----\n";
    assert_format_searchable("adoc", content, "zqadoctoken", "docs/api.adoc").await;
}
