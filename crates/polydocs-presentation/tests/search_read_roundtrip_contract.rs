//! search → read round-trip + read staleness-header parity (findings #12 / #10).
//!
//! Drives the production `RealMcpBackend` over a real SQLite + sqlite-vec
//! database seeded with one chunk via the real `SqliteWriter`. No model
//! download: search runs in `keyword` mode so the `NullEmbedder` fallback never
//! matters and the 80MB all-MiniLM artifact is never fetched.
//!
//! Two contracts are locked here:
//!
//! - #12: an agent's canonical loop is `search` → take a returned `doc_id` →
//!   `read` that `doc_id`. The read must surface the SAME chunk's body that the
//!   search hit pointed at.
//! - #10: the `read` tool must prepend the same `render_chunk_content` staleness
//!   header that the `search` tool's rendered content carries, so an agent
//!   reading a whole document still sees the freshness signal. The header is
//!   applied exactly once (no double-prefix).

use std::sync::Arc;

use chrono::Utc;
use polydocs_domain::{
    BaseUrl, ChunkContent, DocStore, DocsPath, Document, DocumentIdentifier, Library,
    LibraryIdentifier, LibraryName, Title, Url, Writer,
};
use polydocs_infrastructure::dal::SqliteWriter;
use polydocs_presentation::composition::Infrastructure;
use polydocs_presentation::mcp::server::McpBackend;
use serde_json::json;

const CHUNK_BODY: &str = "runtime scheduler internals";

fn library() -> Library {
    Library::new(
        LibraryIdentifier::new("tokio").unwrap(),
        LibraryName::new("tokio").unwrap(),
        BaseUrl::new("https://github.com/tokio-rs/tokio").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://tokio.rs/docs").unwrap(),
    )
}

fn document(identifier: i64, path: &str, content: &str) -> Document {
    Document::new(
        DocumentIdentifier::from(identifier),
        LibraryIdentifier::new("tokio").unwrap(),
        DocsPath::new(path).unwrap(),
        0,
        Title::new("Title").unwrap(),
        ChunkContent::new(content).unwrap(),
        Url::new("https://tokio.rs/docs/x").unwrap(),
        1,
        10,
        Utc::now(),
        vec![],
        None,
    )
}

/// Seed one library + one chunk into a fresh database and return the wired
/// `RealMcpBackend` over that same database.
async fn seed_backend() -> (
    tempfile::TempDir,
    polydocs_presentation::composition::RealMcpBackend,
) {
    // Force FTS5-only mode so building the backend never triggers the 80MB
    // all-MiniLM download; the keyword search below does not need embeddings.
    unsafe {
        std::env::set_var("POLYDOCS_OFFLINE", "1");
    }

    let db_dir = tempfile::tempdir().expect("db tempdir");
    let infra = Infrastructure::build(Some(&db_dir.path().join("polydocs.db")))
        .expect("build infrastructure");

    infra
        .doc_store
        .upsert_library(&library())
        .await
        .expect("library");

    let writer = SqliteWriter::new(Arc::clone(&infra.connection));
    writer
        .write_documents(
            &LibraryIdentifier::new("tokio").unwrap(),
            &[document(1, "docs/a.md", CHUNK_BODY)],
        )
        .await
        .expect("write");

    let backend = infra.build_mcp_backend().await;
    (db_dir, backend)
}

#[tokio::test]
async fn search_then_read_by_doc_id_returns_the_same_chunk() {
    let (_db_dir, backend) = seed_backend().await;

    // search → one hit carrying a doc_id pointing at the seeded chunk.
    let search = backend
        .search(json!({ "query": "runtime", "library": "tokio", "mode": "keyword" }))
        .await
        .expect("search must succeed in keyword mode");
    let hit = &search["results"][0];
    let doc_id = hit["doc_id"]
        .as_i64()
        .expect("search hit must carry a numeric doc_id");
    assert_eq!(hit["path"], "docs/a.md");

    // read that doc_id → the SAME chunk's body must come back.
    let read = backend
        .read(json!({ "doc_id": doc_id }))
        .await
        .expect("read by doc_id must succeed");
    assert_eq!(read["path"], "docs/a.md");
    assert_eq!(read["chunk_index"], 0);
    let read_content = read["content"].as_str().expect("read content");
    assert!(
        read_content.contains(CHUNK_BODY),
        "read(doc_id) must return the same chunk's body the search hit pointed at; got {read_content:?}"
    );
}

#[tokio::test]
async fn read_content_carries_the_same_staleness_header_as_search() {
    let (_db_dir, backend) = seed_backend().await;

    let search = backend
        .search(json!({ "query": "runtime", "library": "tokio", "mode": "keyword" }))
        .await
        .expect("search");
    let doc_id = search["results"][0]["doc_id"].as_i64().expect("doc_id");

    // The search tool must ALSO carry exactly one staleness header. This is the
    // regression guard for the prior double-prefix, where the use-case layer and
    // the presentation layer both rendered a header (in two different date
    // formats).
    let search_content = search["results"][0]["content"]
        .as_str()
        .expect("search content");
    assert_eq!(
        search_content.matches("[updated:").count(),
        1,
        "search content must carry exactly one staleness header (no double-prefix); got {search_content:?}"
    );

    let read = backend
        .read(json!({ "doc_id": doc_id }))
        .await
        .expect("read");
    let read_content = read["content"].as_str().expect("read content");

    // #10: read must prepend the render_chunk_content staleness header, exactly
    // as the search backend does, so a full-document read still shows freshness.
    // The header shows the calendar date only (not the full RFC3339 timestamp).
    let last_updated = read["last_updated"].as_str().expect("last_updated");
    let date = &last_updated[..10];
    let age_days = read["age_days"].as_u64().expect("age_days");
    let staleness_band = read["staleness_band"].as_str().expect("staleness_band");
    let expected_header = format!("[updated: {date}, {age_days} days ago, {staleness_band}]");
    assert!(
        read_content.starts_with(&expected_header),
        "read content must start with the staleness header {expected_header:?}; got {read_content:?}"
    );

    // The header must be applied exactly once (no double-prefix): only one
    // "[updated:" marker precedes the body.
    assert_eq!(
        read_content.matches("[updated:").count(),
        1,
        "read content must carry exactly one staleness header (no double-prefix); got {read_content:?}"
    );
    assert!(
        read_content.ends_with(CHUNK_BODY),
        "the chunk body must follow the header unchanged; got {read_content:?}"
    );
}
