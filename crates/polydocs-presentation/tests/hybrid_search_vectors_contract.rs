//! End-to-end parity proof for the embedder wiring (embedder-vector-1/3).
//!
//! Seeds two documents into a real SQLite + sqlite-vec database via the real
//! `SqliteWriter`, then runs the real `SearchUseCase` (over `SqliteDocStore` +
//! `SqliteVecStore`) with a stub `Embedder` that returns a known query vector.
//! Asserts that the vector-nearest document surfaces in both Semantic and
//! Hybrid modes — proving `documents_vec` is both WRITTEN (Some embedding) and
//! QUERIED, which was the whole point of unifying the use cases over
//! `Arc<dyn Embedder>` instead of the always-empty `NullEmbedder`.
//!
//! Uses ZERO real-model inference: the `StubEmbedder` is a 10-line local impl,
//! so the 80MB all-MiniLM download never runs in `cargo test --all`.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use polydocs_domain::{
    BaseUrl, ChunkContent, DocStore, DocsPath, Document, DocumentIdentifier, Embedder,
    EmbedderError, Embedding, Library, LibraryIdentifier, LibraryName, RrfParameters,
    StalenessThresholds, Title, Url, Writer,
};
use polydocs_infrastructure::dal::{
    SqliteDocStore, SqliteVecStore, SqliteWriter, connection::open_connection,
};
use polydocs_use_case::{
    SearchUseCase,
    dto::{SearchInput, SearchModeDto},
};
use rusqlite::Connection;
use tokio::sync::Mutex;

/// 384-dim unit vector with `1.0` at the given axis, everything else `0.0`.
fn axis_vector(axis: usize) -> Embedding {
    let mut values = vec![0.0_f32; Embedding::DIM];
    values[axis] = 1.0;
    Embedding::new(values).expect("embedding")
}

/// Stub embedder: the query always embeds to `axis_vector(0)`, so the document
/// whose stored embedding is closest (L2) to axis 0 must win the vector search.
/// No model, no download.
struct StubEmbedder;

#[async_trait]
impl Embedder for StubEmbedder {
    async fn embed(&self, _text: &str) -> Result<Embedding, EmbedderError> {
        Ok(axis_vector(0))
    }

    async fn embed_batch<'a>(&self, texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError> {
        Ok(texts.iter().map(|_| axis_vector(0)).collect())
    }
}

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

fn document(identifier: i64, path: &str, content: &str, embedding: Embedding) -> Document {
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
        Some(embedding),
    )
}

fn connection() -> (tempfile::TempDir, Arc<Mutex<Connection>>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");
    (dir, Arc::new(Mutex::new(conn)))
}

#[tokio::test]
async fn hybrid_search_returns_vector_fused_results_when_vectors_exist() {
    let (_dir, connection) = connection();
    let doc_store = Arc::new(SqliteDocStore::new(Arc::clone(&connection)));
    let vec_store = Arc::new(SqliteVecStore::new(Arc::clone(&connection)));

    doc_store.upsert_library(&library()).await.expect("library");

    // Doc A is the FTS5 winner on the query keyword but FAR from the query
    // vector (axis 1). Doc B has no keyword overlap but its embedding IS the
    // query vector (axis 0), so vector search must rank it first.
    let writer = SqliteWriter::new(Arc::clone(&connection));
    writer
        .write_documents(
            &LibraryIdentifier::new("tokio").unwrap(),
            &[
                document(1, "docs/a.md", "runtime runtime runtime", axis_vector(1)),
                document(2, "docs/b.md", "unrelated prose here", axis_vector(0)),
            ],
        )
        .await
        .expect("write");

    let search_use_case = SearchUseCase::with_config(
        Arc::clone(&doc_store),
        Arc::clone(&vec_store),
        Arc::new(Arc::new(StubEmbedder) as Arc<dyn Embedder>),
        RrfParameters::default(),
        StalenessThresholds::default(),
    );

    // Semantic mode: pure vector. Doc B (axis 0 == query) must surface.
    let semantic = search_use_case
        .execute(SearchInput {
            query: "runtime".to_string(),
            library: Some("tokio".to_string()),
            limit: Some(5),
            mode: Some(SearchModeDto::Semantic),
        })
        .await
        .expect("semantic search ok");
    assert!(
        semantic
            .results
            .iter()
            .any(|result| result.path == "docs/b.md"),
        "semantic search must return the vector-nearest doc B (proves documents_vec was written AND queried); got {:?}",
        semantic.results.iter().map(|r| &r.path).collect::<Vec<_>>()
    );

    // Hybrid mode: RRF fuses FTS (doc A) + vector (doc B). Doc B must appear.
    let hybrid = search_use_case
        .execute(SearchInput {
            query: "runtime".to_string(),
            library: Some("tokio".to_string()),
            limit: Some(5),
            mode: Some(SearchModeDto::Hybrid),
        })
        .await
        .expect("hybrid search ok");
    assert!(
        hybrid
            .results
            .iter()
            .any(|result| result.path == "docs/b.md"),
        "hybrid search must fuse in the vector-nearest doc B; got {:?}",
        hybrid.results.iter().map(|r| &r.path).collect::<Vec<_>>()
    );
}
