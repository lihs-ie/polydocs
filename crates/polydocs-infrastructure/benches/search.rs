//! Benchmark: search latency (FTS5 and hybrid)
//!
//! Target: REQ-NF-001 (FTS5 p95 ≤ 100ms) / REQ-NF-002 (hybrid p95 ≤ 200ms).
//!
//! The index is pre-seeded with 60,000 chunks (10 libraries × 6,000 chunks)
//! representing the real-world load. Both `fts5_search` and the combined
//! `fts5_search + vec_search` paths are measured via Criterion so that
//! regression is caught in the nightly cron (`pkf run bench`).

use std::sync::Arc;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use polydocs_domain::{
    BaseUrl, ChunkContent, DocStore, DocsPath, Document, DocumentIdentifier, Embedding, Library,
    LibraryIdentifier, LibraryName, Title, Url, VectorStore,
};
use polydocs_infrastructure::dal::{SqliteDocStore, SqliteVecStore, connection::open_connection};
use tokio::runtime::Runtime;

// ── constants ────────────────────────────────────────────────────────────────

const LIBRARY_COUNT: usize = 10;
const CHUNKS_PER_LIBRARY: usize = 6_000;

// Queries representative of real doc-search workloads.
const QUERIES: &[&str] = &[
    "routing",
    "async await",
    "authentication middleware",
    "error handling",
    "database connection pool",
];

// ── fixture construction ─────────────────────────────────────────────────────

/// Build a single `Document` value (no DB write).
fn make_document(library: &LibraryIdentifier, chunk_index: u32, file_index: u32) -> Document {
    let content = format!(
        "Chunk {chunk_index} in library {}. \
         This chunk contains documentation about routing, async patterns, \
         middleware, authentication, error handling, and database connections. \
         Keyword repetition: async await async error routing authentication.",
        library.as_str()
    );
    Document::new(
        DocumentIdentifier::from(1), // placeholder; real id assigned by DB
        library.clone(),
        DocsPath::new(format!("docs/file-{file_index}.md")).unwrap(),
        chunk_index,
        Title::new(format!("Title {chunk_index}")).unwrap(),
        ChunkContent::new(content).unwrap(),
        Url::new(format!(
            "https://example.com/{}/docs/file-{file_index}",
            library.as_str()
        ))
        .unwrap(),
        1,
        20,
        chrono::Utc::now(),
        vec![],
        None,
    )
}

/// Open an SQLite database in a temporary directory, seed it with 60,000
/// chunks, and return `(Arc<SqliteDocStore>, Arc<SqliteVecStore>)`.
///
/// The `TempDir` is leaked so the backing file outlives the benchmark process.
fn build_seeded_stores() -> (Arc<SqliteDocStore>, Arc<SqliteVecStore>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("bench.db");
    // Keep `dir` alive for the lifetime of the process.
    let _ = Box::leak(Box::new(dir));

    let conn = open_connection(&db_path).expect("open_connection");
    let conn = Arc::new(tokio::sync::Mutex::new(conn));

    let doc_store = Arc::new(SqliteDocStore::new(Arc::clone(&conn)));
    let vec_store = Arc::new(SqliteVecStore::new(Arc::clone(&conn)));

    let runtime = Runtime::new().expect("tokio runtime");

    runtime.block_on(async {
        for lib_index in 0..LIBRARY_COUNT {
            let library_id = LibraryIdentifier::new(format!("lib-{lib_index:02}")).unwrap();
            let library = Library::new(
                library_id.clone(),
                LibraryName::new(format!("Library {lib_index:02}")).unwrap(),
                BaseUrl::new(format!("https://github.com/example/lib-{lib_index:02}")).unwrap(),
                "main".to_string(),
                DocsPath::new("docs").unwrap(),
                BaseUrl::new(format!("https://example.com/lib-{lib_index:02}")).unwrap(),
            );
            doc_store
                .upsert_library(&library)
                .await
                .expect("upsert_library");

            for chunk_index in 0..(CHUNKS_PER_LIBRARY as u32) {
                let file_index = chunk_index / 6; // ~6 chunks per file
                let document = make_document(&library_id, chunk_index % 6, file_index);
                let doc_id = doc_store
                    .upsert_document(&document)
                    .await
                    .expect("upsert_document");

                // Insert a deterministic embedding so the vec table is fully
                // populated and vector search touches real data.
                let embedding = Embedding::new(vec![0.0f32; 384]).unwrap();
                vec_store
                    .upsert(doc_id, &embedding)
                    .await
                    .expect("vec upsert");
            }
        }
    });

    (doc_store, vec_store)
}

// ── benchmark groups ─────────────────────────────────────────────────────────

/// FTS5 search latency — target: p95 ≤ 100ms (REQ-NF-001).
fn bench_fts5_search(criterion: &mut Criterion) {
    let (doc_store, _vec_store) = build_seeded_stores();
    let runtime = Runtime::new().expect("tokio runtime");

    let mut group = criterion.benchmark_group("search/fts5");
    // Collect enough samples to estimate p95 reliably.
    group.sample_size(100);

    for query in QUERIES {
        let doc_store = Arc::clone(&doc_store);
        group.bench_with_input(BenchmarkId::new("query", query), query, |bencher, query| {
            let doc_store = Arc::clone(&doc_store);
            bencher.to_async(&runtime).iter(|| {
                let doc_store = Arc::clone(&doc_store);
                async move {
                    doc_store
                        .fts5_search(query, None, 10)
                        .await
                        .expect("fts5_search")
                }
            });
        });
    }

    group.finish();
}

/// Hybrid search latency (FTS5 + vector) — target: p95 ≤ 200ms (REQ-NF-002).
fn bench_hybrid_search(criterion: &mut Criterion) {
    let (doc_store, vec_store) = build_seeded_stores();
    let runtime = Runtime::new().expect("tokio runtime");

    let query_embedding = Arc::new(Embedding::new(vec![0.1f32; 384]).unwrap());

    let mut group = criterion.benchmark_group("search/hybrid");
    group.sample_size(50);

    for query in QUERIES {
        let doc_store = Arc::clone(&doc_store);
        let vec_store = Arc::clone(&vec_store);
        let embedding = Arc::clone(&query_embedding);
        group.bench_with_input(BenchmarkId::new("query", query), query, |bencher, query| {
            let doc_store = Arc::clone(&doc_store);
            let vec_store = Arc::clone(&vec_store);
            let embedding = Arc::clone(&embedding);
            bencher.to_async(&runtime).iter(|| {
                let doc_store = Arc::clone(&doc_store);
                let vec_store = Arc::clone(&vec_store);
                let embedding = Arc::clone(&embedding);
                async move {
                    // Hybrid = parallel FTS5 + vector search.
                    let (fts5_result, vec_result) = tokio::join!(
                        doc_store.fts5_search(query, None, 10),
                        vec_store.search(&embedding, None, 10),
                    );
                    fts5_result.expect("fts5");
                    vec_result.expect("vec_search");
                }
            });
        });
    }

    group.finish();
}

/// Library-filtered FTS5 — validates that the library WHERE clause adds no
/// prohibitive overhead on a 60,000-chunk index.
fn bench_fts5_with_library_filter(criterion: &mut Criterion) {
    let (doc_store, _vec_store) = build_seeded_stores();
    let runtime = Runtime::new().expect("tokio runtime");

    let library = LibraryIdentifier::new("lib-00").unwrap();

    let mut group = criterion.benchmark_group("search/fts5_filtered");
    group.sample_size(100);

    let doc_store_clone = Arc::clone(&doc_store);
    group.bench_function("routing/lib-00", |bencher| {
        let doc_store = Arc::clone(&doc_store_clone);
        let library = library.clone();
        bencher.to_async(&runtime).iter(|| {
            let doc_store = Arc::clone(&doc_store);
            let library = library.clone();
            async move {
                doc_store
                    .fts5_search("routing", Some(&library), 10)
                    .await
                    .expect("fts5_search")
            }
        });
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_fts5_search,
    bench_hybrid_search,
    bench_fts5_with_library_filter,
);
criterion_main!(benches);
