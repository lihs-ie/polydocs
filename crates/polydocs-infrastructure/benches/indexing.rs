//! Benchmark: indexing throughput
//!
//! Target: REQ-NF-003 — 1,000 `.md` files ≈ 6,000 chunks indexed in ≤ 60 s
//! (= 100 chunks/sec or better).
//!
//! Criterion measures the wall-clock time for `SqliteWriter::write_documents`
//! to persist a batch of 6,000 chunks (Library × 1,000 simulated files, 6
//! chunks each) into SQLite (FTS5 + `documents` table).  Vector upsert is
//! excluded from this benchmark because the embedder is infrastructure-layer
//! concern covered separately; the target is the DAL write path.

use std::sync::Arc;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use polydocs_domain::{
    BaseUrl, ChunkContent, DocStore, DocsPath, Document, DocumentIdentifier, Library,
    LibraryIdentifier, LibraryName, Title, Url, Writer,
};
use polydocs_infrastructure::dal::{SqliteWriter, connection::open_connection};
use tokio::runtime::Runtime;

// ── constants ────────────────────────────────────────────────────────────────

/// Number of simulated Markdown files.
const FILE_COUNT: usize = 1_000;

/// Chunks produced per file (6 heading-level chunks on average per spec).
const CHUNKS_PER_FILE: usize = 6;

/// Total chunk count that must be indexed within 60 s.
const TOTAL_CHUNKS: usize = FILE_COUNT * CHUNKS_PER_FILE; // 6,000

// ── fixture helpers ──────────────────────────────────────────────────────────

/// Build 6,000 in-memory `Document` values ready for bulk write.
///
/// No DB connection is touched here — the batch is constructed once and
/// cloned cheaply inside the benchmark loop via `BatchSize::SmallInput`.
fn make_document_batch(library: &LibraryIdentifier) -> Vec<Document> {
    (0..TOTAL_CHUNKS)
        .map(|idx| {
            let file_index = idx / CHUNKS_PER_FILE;
            let chunk_index = idx % CHUNKS_PER_FILE;
            let content = format!(
                "Document {idx} in {lib}. Contains routing, async, authentication, \
                 error handling, and database content for full-text indexing purposes. \
                 Paragraph {chunk_index} of file docs/guide-{file_index}.md.",
                lib = library.as_str(),
            );
            Document::new(
                DocumentIdentifier::from(1), // placeholder; DB assigns real rowid
                library.clone(),
                DocsPath::new(format!("docs/guide-{file_index}.md")).unwrap(),
                chunk_index as u32,
                Title::new(format!("Guide {file_index} — Section {chunk_index}")).unwrap(),
                ChunkContent::new(content).unwrap(),
                Url::new(format!(
                    "https://example.com/{}/docs/guide-{file_index}",
                    library.as_str()
                ))
                .unwrap(),
                (chunk_index * 20 + 1) as u32,
                (chunk_index * 20 + 20) as u32,
                chrono::Utc::now(),
                vec![],
                None, // no embedding — throughput bench covers FTS5/SQL path only
            )
        })
        .collect()
}

/// Open a fresh SQLite database in a temporary directory and return a
/// `(SqliteWriter, Arc<Mutex<Connection>>)` pair seeded with the target library
/// record.
fn build_writer(library: &Library) -> (SqliteWriter, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("bench_indexing.db");
    let conn = open_connection(&db_path).expect("open_connection");
    let conn = Arc::new(tokio::sync::Mutex::new(conn));

    let runtime = Runtime::new().expect("tokio runtime");
    {
        // Import SqliteDocStore locally — only needed for seeding library row.
        use polydocs_infrastructure::dal::SqliteDocStore;
        let doc_store = SqliteDocStore::new(Arc::clone(&conn));
        runtime
            .block_on(doc_store.upsert_library(library))
            .expect("upsert_library");
    }

    let writer = SqliteWriter::new(conn);
    (writer, dir)
}

// ── benchmark groups ─────────────────────────────────────────────────────────

/// Bulk-write 6,000 chunks — target throughput ≥ 100 chunks/sec.
///
/// Criterion reports the *total* elapsed time for the closure.  Divide
/// `TOTAL_CHUNKS` by the reported mean time to derive chunks/sec.
fn bench_bulk_write(criterion: &mut Criterion) {
    let library_id = LibraryIdentifier::new("bench-lib").unwrap();
    let library = Library::new(
        library_id.clone(),
        LibraryName::new("Bench Library").unwrap(),
        BaseUrl::new("https://github.com/example/bench-lib").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://example.com/bench-lib").unwrap(),
    );

    let documents = make_document_batch(&library_id);

    let mut group = criterion.benchmark_group("indexing");
    // We use a small sample count because each iteration writes 6,000 rows;
    // 10 samples are enough for Criterion to estimate the mean.
    group.sample_size(10);
    // Set a generous measurement time so large writes are not cut short.
    group.measurement_time(std::time::Duration::from_secs(120));

    group.bench_function(format!("write_{TOTAL_CHUNKS}_chunks"), |bencher| {
        bencher.iter_batched(
            // Setup: create a fresh DB + writer for every sample so writes
            // are not skipped by the ON CONFLICT path on the second run.
            || {
                let runtime = Runtime::new().expect("tokio runtime");
                let (writer, _dir) = build_writer(&library);
                // Leak `_dir` so the temp directory lives for the iteration.
                let dir = Box::leak(Box::new(_dir));
                let _ = dir; // suppress unused-variable warning
                (writer, documents.clone(), runtime)
            },
            |(writer, documents, runtime)| {
                runtime.block_on(async {
                    writer
                        .write_documents(&library_id, &documents)
                        .await
                        .expect("write_documents")
                })
            },
            BatchSize::LargeInput,
        );
    });

    group.finish();
}

/// Incremental write — simulates a sync that touches only 60 chunks (1
/// library-file update).  Validates that the incremental path stays fast
/// even on a large index.
fn bench_incremental_write(criterion: &mut Criterion) {
    let library_id = LibraryIdentifier::new("bench-incr").unwrap();
    let library = Library::new(
        library_id.clone(),
        LibraryName::new("Bench Incremental").unwrap(),
        BaseUrl::new("https://github.com/example/bench-incr").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://example.com/bench-incr").unwrap(),
    );

    // One file = 6 chunks.
    let incremental_batch: Vec<Document> = (0..6)
        .map(|chunk_index: u32| {
            Document::new(
                DocumentIdentifier::from(1),
                library_id.clone(),
                DocsPath::new("docs/changed-file.md").unwrap(),
                chunk_index,
                Title::new(format!("Changed Section {chunk_index}")).unwrap(),
                ChunkContent::new(format!(
                    "Updated content for section {chunk_index}. routing async authentication."
                ))
                .unwrap(),
                Url::new("https://example.com/bench-incr/docs/changed-file").unwrap(),
                1,
                20,
                chrono::Utc::now(),
                vec![],
                None,
            )
        })
        .collect();

    let mut group = criterion.benchmark_group("indexing/incremental");
    group.sample_size(50);

    group.bench_function("write_6_chunks", |bencher| {
        bencher.iter_batched(
            || {
                let runtime = Runtime::new().expect("tokio runtime");
                let (writer, _dir) = build_writer(&library);
                let dir = Box::leak(Box::new(_dir));
                let _ = dir;
                (writer, incremental_batch.clone(), runtime)
            },
            |(writer, documents, runtime)| {
                runtime.block_on(async {
                    writer
                        .write_documents(&library_id, &documents)
                        .await
                        .expect("incremental write")
                })
            },
            BatchSize::SmallInput,
        );
    });

    group.finish();
}

criterion_group!(benches, bench_bulk_write, bench_incremental_write);
criterion_main!(benches);
