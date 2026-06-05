//! Composition-layer offline-fallback contract (LAYER 1 → LAYER 2).
//!
//! These are the tests the plan listed under
//! "OFFLINE FALLBACK TEST (presentation/composition, no model)" but that were
//! never written. They lock the production wiring that `cargo build` alone does
//! not validate:
//!
//!   * `Infrastructure::ensure_embedder` — the LAYER 1 `Err(error) =>` arm that
//!     substitutes `NullEmbedder` when the model cannot be loaded (offline /
//!     download fail / missing files). A future refactor that drops that arm,
//!     or makes `with_download` panic instead of returning `Err`, would
//!     silently re-break offline `add`; this file is the guard.
//!   * `build_add_library_manual_use_case` → `build_documents_with_embed`
//!     (LAYER 2) → writer DELETE-on-`None` — proving an offline `add` runs to
//!     completion (exit-0 equivalent: `Ok` output) with `documents_vec` empty.
//!   * `build_search_use_case(true)` cache-non-poisoning — the throwaway-Null
//!     branch must NOT populate the `ensure_embedder` `OnceCell`.
//!   * `RealMcpBackend.search` over the real (type-flipped)
//!     `SearchUseCase<_, _, Arc<dyn Embedder>>` — locks the `build_mcp_backend`
//!     wiring, which the `mcp_contract` tests (InMemoryBackend/BootstrapBackend)
//!     never touch.
//!
//! No real-model inference and no network: `POLYDOCS_OFFLINE=1` plus an empty
//! `XDG_DATA_HOME` guarantees `with_download` returns `Err(Unavailable)` →
//! `NullEmbedder`, and the git clone is served from a local bare repo via
//! `Git2Cloner::with_url_rewrite`. This file is a SINGLE-test-binary per Cargo
//! integration-test semantics, but it still sets process-global env, so all
//! cases live in one `#[tokio::test]` to keep the env mutation unambiguous and
//! race-free within this binary.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use chrono::{DateTime, Utc};
use git2::{IndexAddOption, Repository, Signature};
use polydocs_domain::{DocStore, Embedder, GitClient, LibraryIdentifier};
use polydocs_infrastructure::git::Git2Cloner;
use polydocs_presentation::composition::Infrastructure;
use polydocs_presentation::mcp::server::McpBackend;
use polydocs_use_case::{AddLibraryManualUseCase, dto::AddLibraryInput};
use rusqlite::params;
use serde_json::json;

const FAKE_PUBLIC_URL: &str = "https://example.invalid/polydocs-offline-fixture.git";

/// Build a local bare git repo with `docs/guide.md` and return its on-disk path
/// plus the author-time of the commit that introduced `docs/guide.md`. Cloned
/// via `with_url_rewrite`, so no network is ever touched.
///
/// The returned author-time is the EXACT value the real `Git2GitClient::blame`
/// will fold into `Document.last_updated`: git stores author-time at
/// seconds precision, so this mirrors `DateTime::<Utc>::from_timestamp(secs, 0)`
/// (see `git_time_to_utc` in the git client). The end-to-end staleness
/// assertion compares the persisted `last_updated` against this value to prove
/// blame actually drove the timestamp (and did not silently degrade to
/// `Utc::now()` on a path-reconstruction mismatch — the design's highest risk).
fn build_local_repo(root: &Path) -> (PathBuf, DateTime<Utc>) {
    let work_path = root.join("work");
    let remote_path = root.join("remote.git");
    fs::create_dir_all(&work_path).expect("work dir");

    let repo = Repository::init(&work_path).expect("init work repo");
    write_file(
        &work_path,
        "docs/guide.md",
        "# Guide\n\nOffline indexing keyword: runtime.\n",
    );
    let author_time = commit_all(&repo, "initial docs");

    Repository::init_bare(&remote_path).expect("init bare remote");
    let mut remote = repo
        .remote("origin", remote_path.to_str().expect("remote path"))
        .expect("add remote");
    remote
        .push(&["+refs/heads/main:refs/heads/main"], None)
        .expect("push main");

    (remote_path, author_time)
}

fn write_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
    fs::write(path, content).expect("write file");
}

/// Author-time pinned far in the past (2021-06-15T12:00:00Z). A FIXED past
/// instant — not `Signature::now()` — so the end-to-end staleness assertion can
/// distinguish a real blame-derived `last_updated` from an `Utc::now()`
/// soft-degrade fallback. If path reconstruction silently broke, blame would
/// return NotFound and `last_updated` would land within seconds of "now",
/// failing the `< now - 1 year` guard.
const FIXTURE_AUTHOR_EPOCH_SECONDS: i64 = 1_623_758_400;

fn commit_all(repo: &Repository, message: &str) -> DateTime<Utc> {
    let mut index = repo.index().expect("index");
    index
        .add_all(["*"], IndexAddOption::DEFAULT, None)
        .expect("add all");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("tree");
    let git_time = git2::Time::new(FIXTURE_AUTHOR_EPOCH_SECONDS, 0);
    let signature =
        Signature::new("Polydocs Test", "polydocs@example.com", &git_time).expect("signature");
    repo.commit(
        Some("refs/heads/main"),
        &signature,
        &signature,
        message,
        &tree,
        &[],
    )
    .expect("commit");
    repo.set_head("refs/heads/main").expect("set head");

    // Mirror `git_time_to_utc`: seconds precision, zero nanos. This is the exact
    // value blame folds into `Document.last_updated`.
    DateTime::<Utc>::from_timestamp(FIXTURE_AUTHOR_EPOCH_SECONDS, 0).expect("fixture author-time")
}

/// Count rows in `documents_vec` via the shared `Infrastructure` connection.
async fn documents_vec_count(infra: &Infrastructure) -> i64 {
    let connection = infra.connection.lock().await;
    connection
        .query_row("SELECT count(*) FROM documents_vec", params![], |row| {
            row.get::<_, i64>(0)
        })
        .expect("count documents_vec")
}

/// Count rows in `documents` (FTS-backed content table) for a library.
async fn documents_count(infra: &Infrastructure, library: &str) -> i64 {
    let connection = infra.connection.lock().await;
    connection
        .query_row(
            "SELECT count(*) FROM documents WHERE library = ?1",
            params![library],
            |row| row.get::<_, i64>(0),
        )
        .expect("count documents")
}

#[tokio::test]
async fn offline_composition_falls_back_to_null_and_indexes_without_vectors() {
    // SAFETY: this is the only test in this integration-test binary, so the
    // process-global env mutation cannot race another test. `XDG_DATA_HOME`
    // points at an empty temp dir so `mini_lm_model_directory()` resolves to a
    // path with no cached model, and `POLYDOCS_OFFLINE=1` then forces
    // `with_download` → `Err(Unavailable)` regardless of the developer's real
    // model cache.
    let env_dir = tempfile::tempdir().expect("env tempdir");
    unsafe {
        std::env::set_var("POLYDOCS_OFFLINE", "1");
        std::env::set_var("XDG_DATA_HOME", env_dir.path());
    }

    let db_dir = tempfile::tempdir().expect("db tempdir");
    let repo_dir = tempfile::tempdir().expect("repo tempdir");
    let clone_dir = tempfile::tempdir().expect("clone tempdir");

    let (remote_path, author_time) = build_local_repo(repo_dir.path());

    let infra = Infrastructure::build(Some(&db_dir.path().join("polydocs.db")))
        .expect("build infrastructure");

    // ── Assertion (a): LAYER 1 — ensure_embedder must NOT panic offline and
    // must resolve to the NullEmbedder fallback (its embed_batch returns
    // Err(Unavailable)). This directly locks the `Err(error) =>` arm.
    let embedder = infra.ensure_embedder().await;
    let probe = embedder
        .embed_batch(&["probe"])
        .await
        .expect_err("offline embedder must be the Null fallback (embed_batch == Err)");
    assert!(
        matches!(probe, polydocs_domain::EmbedderError::Unavailable),
        "offline fallback must be NullEmbedder (Unavailable); got {probe:?}"
    );

    // ── Cache-non-poisoning: build_search_use_case(true) wires a throwaway
    // NullEmbedder WITHOUT consulting/repopulating the OnceCell. We cannot peek
    // the private cell, so we assert the observable invariant: calling it does
    // not change the already-cached (offline-Null) decision, and a subsequent
    // ensure_embedder still yields the same Null fallback.
    let _search_no_embed = infra.build_search_use_case(true).await;
    let embedder_again = infra.ensure_embedder().await;
    assert!(
        embedder_again.embed_batch(&["probe"]).await.is_err(),
        "ensure_embedder must remain the offline Null fallback after a no_embed search build"
    );

    // ── Assertion (b): LAYER 1 → LAYER 2 — an offline `add` runs end-to-end and
    // returns Ok (the CLI exit-0 path) with documents_vec EMPTY. We drive the
    // REAL manual add use case built from the real Infrastructure parts and the
    // real shared embedder; the only test substitution is the cloner's URL
    // rewrite (network avoidance), not the wiring under test.
    let cloner_with_rewrite = Arc::new(
        Git2Cloner::new(None)
            .with_url_rewrite(FAKE_PUBLIC_URL, remote_path.to_str().expect("remote path")),
    );
    let add_manual = AddLibraryManualUseCase::new(
        Arc::clone(&infra.unit_of_work),
        cloner_with_rewrite,
        Arc::clone(&infra.parser_registry),
        Arc::new(infra.ensure_embedder().await),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    );

    let input = AddLibraryInput {
        library_identifier: Some("offline-lib".to_string()),
        preset_name: None,
        url: Some(FAKE_PUBLIC_URL.to_string()),
        branch: Some("main".to_string()),
        docs_path: Some("docs".to_string()),
        base_url: None,
        version: Some("offline-lib".to_string()),
        extensions: Some(vec!["md".to_string()]),
        no_embed: false,
    };

    let output = add_manual
        .execute(input, &*infra.preset_registry, true, false)
        .await
        .expect("offline add must succeed (Ok == CLI exit 0) despite no model");

    assert!(
        output.indexed_doc_count >= 1,
        "offline add must still index FTS5 content; got {} chunks",
        output.indexed_doc_count
    );
    assert!(
        documents_count(&infra, "offline-lib").await >= 1,
        "FTS5 documents row must be written even with no embeddings"
    );
    assert_eq!(
        documents_vec_count(&infra).await,
        0,
        "offline add must leave documents_vec EMPTY (every Document has embedding=None)"
    );

    // ── Phase D staleness: the indexed document's last_updated must equal the
    // fixture's pinned git author-time (2021-06-15), proving git blame actually
    // drove last_updated end-to-end and did NOT silently degrade to Utc::now()
    // on a path-reconstruction mismatch (the design's highest risk).
    let library = LibraryIdentifier::new("offline-lib").expect("library identifier");
    let hits = infra
        .doc_store
        .fts5_search("runtime", Some(&library), 1)
        .await
        .expect("fts5 search");
    let identifiers: Vec<_> = hits.iter().map(|(identifier, _)| *identifier).collect();
    let documents = infra
        .doc_store
        .fetch_documents(&identifiers)
        .await
        .expect("fetch documents");
    assert!(
        !documents.is_empty(),
        "indexed document must be retrievable"
    );
    assert_eq!(
        documents[0].last_updated, author_time,
        "last_updated must be the git-blame author-time, not Utc::now()"
    );

    // ── RealMcpBackend wiring: build the production MCP backend over the real
    // (type-flipped) SearchUseCase<_, _, Arc<dyn Embedder>> and exercise search.
    // Locks composition.rs:329/351 — the `build_search_use_case(false)` type
    // that the InMemoryBackend/BootstrapBackend mcp_contract tests never touch.
    // Offline, semantic/hybrid degrades to FTS5, so a keyword search returns the
    // indexed chunk.
    let backend = infra.build_mcp_backend().await;
    let response = backend
        .search(json!({ "query": "runtime", "library": "offline-lib" }))
        .await
        .expect("RealMcpBackend search must succeed in FTS5-only mode");
    let results = response["results"]
        .as_array()
        .expect("search response has results array");
    assert!(
        !results.is_empty(),
        "RealMcpBackend must return the FTS5-indexed chunk for the keyword query; got {response}"
    );

    unsafe {
        std::env::remove_var("POLYDOCS_OFFLINE");
        std::env::remove_var("XDG_DATA_HOME");
    }
}
