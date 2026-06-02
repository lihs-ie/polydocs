//! Benchmark: diff index vs full rebuild — REQ-NF-005
//!
//! Target: diff index on 10% changed chunks must complete in ≤ 20% of full
//! rebuild time.
//!
//! Scenario:
//! - Full rebuild: write all 60,000 chunks (10 libraries × 6,000 chunks) into
//!   a fresh database and measure the write time.
//! - Diff index: pre-seed a 60,000-chunk database, then write only the 6,000
//!   chunks (10%) corresponding to changed files (path-filtered diff) and
//!   measure that write time.
//!
//! The ratio `diff_time / full_time ≤ 0.20` is asserted at the end so that
//! the CI nightly run fails on regression.
//!
//! Design note: the diff-index advantage comes from two factors:
//! (a) only the 10% changed files are passed to `write_documents`, so SQL
//!     statement count is 10× smaller.
//! (b) unchanged rows are not re-submitted at all — unlike full rebuild they
//!     never touch the UNIQUE(library, path, chunk_index) upsert path.

use std::{sync::Arc, time::Instant};

use criterion::{Criterion, criterion_group, criterion_main};
use polydocs_domain::{
    BaseUrl, ChunkContent, DocStore, DocsPath, Document, DocumentIdentifier, Library,
    LibraryIdentifier, LibraryName, Title, Url, Writer,
};
use polydocs_infrastructure::dal::{SqliteDocStore, SqliteWriter, connection::open_connection};
use tokio::runtime::Runtime;

// ── scale constants ───────────────────────────────────────────────────────────

/// 10 libraries × 6,000 chunks = 60,000 total chunks (REQ-NF-005 scale).
const LIBRARY_COUNT: usize = 10;

/// Chunks per library (6 heading-level chunks × 1,000 files).
const CHUNKS_PER_LIBRARY: usize = 6_000;

/// Files per library (each file contributes exactly 6 chunks).
const FILES_PER_LIBRARY: usize = CHUNKS_PER_LIBRARY / 6; // 1,000

/// Number of files changed in the 10% diff scenario: 100 files × 6 chunks = 600.
const CHANGED_FILES_PER_LIBRARY: usize = FILES_PER_LIBRARY / 10; // 100

/// Diff index must finish within this fraction of full rebuild time (REQ-NF-005).
const MAX_RATIO: f64 = 0.20;

// ── document helpers ──────────────────────────────────────────────────────────

fn make_document(
    library: &LibraryIdentifier,
    file_index: usize,
    chunk_index: u32,
    content_prefix: &str,
) -> Document {
    let content = format!(
        "{content_prefix} chunk {chunk_index} in library {}. \
         Documentation about routing, async patterns, middleware, \
         authentication, error handling, and database connections. \
         File docs/guide-{file_index}.md section {chunk_index}.",
        library.as_str(),
    );
    Document::new(
        DocumentIdentifier::from(1),
        library.clone(),
        DocsPath::new(format!("docs/guide-{file_index}.md")).unwrap(),
        chunk_index,
        Title::new(format!("Guide {file_index} — Section {chunk_index}")).unwrap(),
        ChunkContent::new(content).unwrap(),
        Url::new(format!(
            "https://example.com/{}/docs/guide-{file_index}",
            library.as_str()
        ))
        .unwrap(),
        chunk_index * 20 + 1,
        chunk_index * 20 + 20,
        chrono::Utc::now(),
        vec![],
        None,
    )
}

/// Build the full 6,000-chunk batch for one library.
fn make_full_batch(library_id: &LibraryIdentifier) -> Vec<Document> {
    (0..FILES_PER_LIBRARY)
        .flat_map(|file_index| {
            (0..6u32).map(move |chunk_index| {
                make_document(library_id, file_index, chunk_index, "original")
            })
        })
        .collect()
}

/// Build the 600-chunk diff batch (10% of files) for one library.
///
/// Content differs from `make_full_batch` so the upsert path actually performs
/// an UPDATE rather than a no-op skip, matching a real incremental sync.
fn make_diff_batch(library_id: &LibraryIdentifier) -> Vec<Document> {
    (0..CHANGED_FILES_PER_LIBRARY)
        .flat_map(|file_index| {
            (0..6u32).map(move |chunk_index| {
                make_document(library_id, file_index, chunk_index, "updated")
            })
        })
        .collect()
}

// ── database helpers ──────────────────────────────────────────────────────────

struct TempDatabase {
    writer: SqliteWriter,
    doc_store: SqliteDocStore,
    /// Keeps the temp dir alive for the lifetime of this struct.
    _directory: tempfile::TempDir,
}

fn open_empty_database() -> TempDatabase {
    let directory = tempfile::tempdir().expect("tempdir");
    let db_path = directory.path().join("bench.db");
    let conn = open_connection(&db_path).expect("open_connection");
    let conn = Arc::new(tokio::sync::Mutex::new(conn));
    TempDatabase {
        writer: SqliteWriter::new(Arc::clone(&conn)),
        doc_store: SqliteDocStore::new(Arc::clone(&conn)),
        _directory: directory,
    }
}

/// Build and return a vector of (Library, LibraryIdentifier) for all 10 libraries.
fn make_all_libraries() -> Vec<(Library, LibraryIdentifier)> {
    (0..LIBRARY_COUNT)
        .map(|i| {
            let library_id = LibraryIdentifier::new(format!("lib-{i:02}")).unwrap();
            let library = Library::new(
                library_id.clone(),
                LibraryName::new(format!("Library {i:02}")).unwrap(),
                BaseUrl::new(format!("https://github.com/example/lib-{i:02}")).unwrap(),
                "main".to_string(),
                DocsPath::new("docs").unwrap(),
                BaseUrl::new(format!("https://example.com/lib-{i:02}")).unwrap(),
            );
            (library, library_id)
        })
        .collect()
}

// ── benchmark ─────────────────────────────────────────────────────────────────

/// REQ-NF-005: diff index ≤ 20% of full rebuild time at 60,000-chunk scale.
///
/// Criterion's built-in timing is not used here because we need the two
/// absolute durations (full rebuild vs diff) to compute and assert the ratio.
/// `iter_custom` lets us time only the write path, excluding DB setup/teardown.
fn bench_diff_index_ratio(criterion: &mut Criterion) {
    let runtime = Runtime::new().expect("tokio runtime");
    let all_libraries = make_all_libraries();

    // ── full rebuild ──────────────────────────────────────────────────────────

    let mut full_rebuild_durations: Vec<f64> = Vec::new();

    {
        let mut group = criterion.benchmark_group("diff_index/full_rebuild_60000");
        group.sample_size(10);
        group.measurement_time(std::time::Duration::from_secs(180));

        group.bench_function("write_all_chunks", |bencher| {
            bencher.iter_custom(|iterations| {
                let mut total_duration = std::time::Duration::ZERO;

                for _ in 0..iterations {
                    // Fresh database per iteration so all 60,000 rows are inserted.
                    let database = open_empty_database();

                    // Seed library metadata (not counted in the measured window).
                    runtime.block_on(async {
                        for (library, _) in &all_libraries {
                            database
                                .doc_store
                                .upsert_library(library)
                                .await
                                .expect("upsert_library");
                        }
                    });

                    // Measure the write path only.
                    let start = Instant::now();
                    runtime.block_on(async {
                        for (_, library_id) in &all_libraries {
                            let batch = make_full_batch(library_id);
                            database
                                .writer
                                .write_documents(library_id, &batch)
                                .await
                                .expect("full write_documents");
                        }
                    });
                    let elapsed = start.elapsed();

                    total_duration += elapsed;
                    full_rebuild_durations.push(elapsed.as_secs_f64());
                }

                total_duration
            });
        });

        group.finish();
    }

    // ── diff index (10% changed) ──────────────────────────────────────────────

    let mut diff_index_durations: Vec<f64> = Vec::new();

    {
        let mut group = criterion.benchmark_group("diff_index/diff_10pct_6000");
        group.sample_size(10);
        group.measurement_time(std::time::Duration::from_secs(120));

        group.bench_function("write_changed_chunks_only", |bencher| {
            bencher.iter_custom(|iterations| {
                let mut total_duration = std::time::Duration::ZERO;

                for _ in 0..iterations {
                    // Pre-seed with 60,000 chunks — this setup is NOT measured.
                    let database = open_empty_database();
                    runtime.block_on(async {
                        for (library, library_id) in &all_libraries {
                            database
                                .doc_store
                                .upsert_library(library)
                                .await
                                .expect("upsert_library");
                            let full_batch = make_full_batch(library_id);
                            database
                                .writer
                                .write_documents(library_id, &full_batch)
                                .await
                                .expect("seed write_documents");
                        }
                    });

                    // Measure only the diff write (6,000 changed chunks, 10 libs × 600).
                    let start = Instant::now();
                    runtime.block_on(async {
                        for (_, library_id) in &all_libraries {
                            let diff_batch = make_diff_batch(library_id);
                            database
                                .writer
                                .write_documents(library_id, &diff_batch)
                                .await
                                .expect("diff write_documents");
                        }
                    });
                    let elapsed = start.elapsed();

                    total_duration += elapsed;
                    diff_index_durations.push(elapsed.as_secs_f64());
                }

                total_duration
            });
        });

        group.finish();
    }

    // ── ratio assertion (REQ-NF-005) ──────────────────────────────────────────

    if full_rebuild_durations.is_empty() || diff_index_durations.is_empty() {
        // No samples collected (e.g., `--bench-filter` excluded them); skip.
        return;
    }

    let full_mean =
        full_rebuild_durations.iter().sum::<f64>() / full_rebuild_durations.len() as f64;
    let diff_mean = diff_index_durations.iter().sum::<f64>() / diff_index_durations.len() as f64;
    let ratio = diff_mean / full_mean;

    println!(
        "\n[REQ-NF-005] full_rebuild_mean={full_mean:.3}s  \
         diff_index_mean={diff_mean:.3}s  ratio={ratio:.1}%  \
         threshold={}%",
        (MAX_RATIO * 100.0) as u32
    );

    assert!(
        ratio <= MAX_RATIO,
        "REQ-NF-005 FAIL: diff index ({diff_mean:.3}s) is {:.1}% of full \
         rebuild ({full_mean:.3}s), exceeds the 20% threshold. \
         Check path-filtered diff logic and UNIQUE upsert skip.",
        ratio * 100.0
    );

    println!(
        "[REQ-NF-005] PASS: ratio={ratio:.1}%  ≤  {}%",
        (MAX_RATIO * 100.0) as u32
    );
}

criterion_group!(benches, bench_diff_index_ratio);
criterion_main!(benches);
