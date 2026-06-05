//! Sync integration tests (T2/T3/T4): BUG1 + BUG3 correctness.
//!
//! These tests exercise the full sync pipeline with a real on-disk git repo
//! and real infrastructure (SQLite + parser + chunker). No network: the URL
//! is rewritten to a local bare repo via `Git2Cloner::with_url_rewrite`.
//!
//! All three tests use `force = true` so they are independent of diff-mode
//! (which requires to_sha local fetch — Phase J scope).
//!
//! The add use case (manual) is used for the initial index.  Add and sync share
//! the SAME clone_root so the already-checked-out working tree is reused by
//! sync's `collect_docs_paths` (sync does not re-clone, it works on the
//! existing checkout under `<clone_root>/<library_name>/`).
//!
//! - T2: A file under docs_path that is listed as changed must be re-indexed
//!   (BUG1: collect_docs_paths path-namespace fix).
//! - T3: A file deleted from docs must have its chunks removed (BUG1: delete key fix).
//! - T4: A file that shrinks (fewer chunks on re-sync) must leave no stale
//!   surplus chunks (BUG3: delete-before-write fix).

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use git2::{IndexAddOption, Repository, Signature};
use polydocs_domain::GitClient;
use polydocs_infrastructure::git::Git2Cloner;
use polydocs_presentation::composition::Infrastructure;
use polydocs_use_case::{
    AddLibraryManualUseCase, SyncLibraryUseCase,
    dto::{AddLibraryInput, SyncLibraryInput},
};
use rusqlite::params;

const FAKE_URL: &str = "https://example.invalid/sync-integration-fixture.git";
const FIXTURE_AUTHOR_EPOCH_SECONDS: i64 = 1_623_758_400;

fn write_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create parent dir");
    fs::write(path, content).expect("write file");
}

fn commit_all(repo: &Repository, message: &str) {
    let mut index = repo.index().expect("index");
    index
        .add_all(["*"], IndexAddOption::DEFAULT, None)
        .expect("add all");
    index
        .update_all(["*"], None)
        .expect("update (stage removals)");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("tree");
    let git_time = git2::Time::new(FIXTURE_AUTHOR_EPOCH_SECONDS, 0);
    let signature = Signature::new("Test", "test@example.com", &git_time).expect("signature");
    let parent_oid = repo
        .head()
        .ok()
        .and_then(|head| head.target())
        .and_then(|oid| repo.find_commit(oid).ok());
    let parents: Vec<&git2::Commit<'_>> = parent_oid.iter().collect();
    repo.commit(
        Some("refs/heads/main"),
        &signature,
        &signature,
        message,
        &tree,
        &parents,
    )
    .expect("commit");
    repo.set_head("refs/heads/main").expect("set head");
}

/// Build a local git repo and a bare remote, return (remote_path, work_path).
fn init_repo(root: &Path, initial_files: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    let work_path = root.join("work");
    let remote_path = root.join("remote.git");
    fs::create_dir_all(&work_path).expect("work dir");

    let repo = Repository::init(&work_path).expect("init work repo");
    for (relative, content) in initial_files {
        write_file(&work_path, relative, content);
    }
    commit_all(&repo, "initial");

    Repository::init_bare(&remote_path).expect("init bare remote");
    let mut remote = repo
        .remote("origin", remote_path.to_str().expect("remote path"))
        .expect("add remote");
    remote
        .push(&["+refs/heads/main:refs/heads/main"], None)
        .expect("push main");

    (remote_path, work_path)
}

async fn doc_count_for_path(infra: &Infrastructure, library: &str, path: &str) -> i64 {
    let connection = infra.connection.lock().await;
    connection
        .query_row(
            "SELECT count(*) FROM documents WHERE library = ?1 AND path = ?2",
            params![library, path],
            |row| row.get::<_, i64>(0),
        )
        .expect("count documents for path")
}

async fn doc_count(infra: &Infrastructure, library: &str) -> i64 {
    let connection = infra.connection.lock().await;
    connection
        .query_row(
            "SELECT count(*) FROM documents WHERE library = ?1",
            params![library],
            |row| row.get::<_, i64>(0),
        )
        .expect("count documents")
}

async fn path_content_contains(
    infra: &Infrastructure,
    library: &str,
    path: &str,
    needle: &str,
) -> bool {
    let connection = infra.connection.lock().await;
    let like = format!("%{needle}%");
    connection
        .query_row(
            "SELECT count(*) FROM documents \
             WHERE library = ?1 AND path = ?2 AND content LIKE ?3",
            params![library, path, like],
            |row| row.get::<_, i64>(0),
        )
        .expect("count matching content")
        > 0
}

// ─────────────────────────────────────────────────────────────────────────────
// T2: sync force mode re-indexes a changed file
// ─────────────────────────────────────────────────────────────────────────────

/// T2: A file under docs_path must be re-indexed by force sync.
///
/// BUG1 root: `collect_docs_paths` used the docs_path as prefix (producing
/// "docs/guide.md") while parsed files are stored as docs-dir-relative
/// ("guide.md"). The filter never matched → 0 docs written.
#[tokio::test]
async fn sync_force_reindexes_changed_file() {
    let env_dir = tempfile::tempdir().expect("env tempdir");
    unsafe {
        std::env::set_var("XDG_DATA_HOME", env_dir.path());
        std::env::set_var("POLYDOCS_OFFLINE", "1");
    }

    let repo_dir = tempfile::tempdir().expect("repo tempdir");
    let db_dir = tempfile::tempdir().expect("db tempdir");
    // add and sync share the same clone_root so sync can find the checked-out repo.
    let clone_dir = tempfile::tempdir().expect("clone tempdir");

    let (remote_path, _) = init_repo(
        repo_dir.path(),
        &[("docs/guide.md", "# Guide\n\nContent runtime.\n")],
    );
    let remote_str = remote_path.to_str().expect("remote path").to_string();

    let infra = Infrastructure::build(Some(&db_dir.path().join("polydocs.db")))
        .expect("build infrastructure");
    let embedder = Arc::new(infra.ensure_embedder().await);

    // Initial add — clones into clone_dir/sync-t2/.
    AddLibraryManualUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(
        AddLibraryInput {
            library_identifier: Some("sync-t2".to_string()),
            preset_name: None,
            url: Some(FAKE_URL.to_string()),
            branch: Some("main".to_string()),
            docs_path: Some("docs".to_string()),
            base_url: None,
            version: Some("sync-t2".to_string()),
            extensions: Some(vec!["md".to_string()]),
            no_embed: false,
        },
        &*infra.preset_registry,
        true,
        false,
    )
    .await
    .expect("add must succeed");

    let after_add = doc_count(&infra, "sync-t2").await;
    assert!(after_add >= 1, "add must index at least 1 chunk");

    // Remove POLYDOCS_OFFLINE so SyncLibraryUseCase (reads env at construction)
    // does not bail with OfflineModeActive.
    unsafe {
        std::env::remove_var("POLYDOCS_OFFLINE");
    }

    // Sync re-uses the same clone_dir (checkout under clone_dir/sync-t2/).
    let output = SyncLibraryUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(SyncLibraryInput {
        library_name: Some("sync-t2".to_string()),
        force: true,
        no_embed: false,
    })
    .await
    .expect("sync must succeed");

    let result = &output.synced_libraries[0];
    assert!(
        result.added_chunk_count >= 1,
        "force sync must re-index at least 1 chunk (BUG1 fix); got added_chunk_count={}",
        result.added_chunk_count
    );

    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// T3: sync force mode removes deleted file chunks
// ─────────────────────────────────────────────────────────────────────────────

/// T3: A file deleted from docs must have its chunks removed.
///
/// BUG1 root: `partition_changed_paths` joined docs_dir + "docs/guide.md"
/// (double docs/ prefix) → path never existed → every file classified as
/// deleted but delete called with repo-root-relative key ("docs/guide.md")
/// while rows are stored under "guide.md" → 0 rows deleted.
#[tokio::test]
async fn sync_force_removes_deleted_file_chunks() {
    let env_dir = tempfile::tempdir().expect("env tempdir");
    unsafe {
        std::env::set_var("XDG_DATA_HOME", env_dir.path());
        std::env::set_var("POLYDOCS_OFFLINE", "1");
    }

    let repo_dir = tempfile::tempdir().expect("repo tempdir");
    let db_dir = tempfile::tempdir().expect("db tempdir");
    let clone_dir = tempfile::tempdir().expect("clone tempdir");

    let (remote_path, work_path) = init_repo(
        repo_dir.path(),
        &[
            ("docs/guide.md", "# Guide\n\nContent.\n"),
            ("docs/extra.md", "# Extra\n\nExtra file.\n"),
        ],
    );
    let remote_str = remote_path.to_str().expect("remote path").to_string();

    let infra = Infrastructure::build(Some(&db_dir.path().join("polydocs.db")))
        .expect("build infrastructure");
    let embedder = Arc::new(infra.ensure_embedder().await);

    // Initial add — indexes both guide.md and extra.md.
    AddLibraryManualUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(
        AddLibraryInput {
            library_identifier: Some("sync-t3".to_string()),
            preset_name: None,
            url: Some(FAKE_URL.to_string()),
            branch: Some("main".to_string()),
            docs_path: Some("docs".to_string()),
            base_url: None,
            version: Some("sync-t3".to_string()),
            extensions: Some(vec!["md".to_string()]),
            no_embed: false,
        },
        &*infra.preset_registry,
        true,
        false,
    )
    .await
    .expect("add must succeed");

    let extra_after_add = doc_count_for_path(&infra, "sync-t3", "extra.md").await;
    assert!(extra_after_add >= 1, "extra.md must be indexed after add");

    // Delete extra.md from the working copy and push. Also delete it from the
    // local checkout under clone_dir/sync-t3/docs/ so the filesystem reflects
    // the deletion that force-sync's partition logic will detect.
    {
        let repo = Repository::open(&work_path).expect("open work repo");
        fs::remove_file(work_path.join("docs/extra.md")).expect("remove extra.md from work");
        commit_all(&repo, "remove extra.md");
        let mut remote = repo.find_remote("origin").expect("remote");
        remote
            .push(&["+refs/heads/main:refs/heads/main"], None)
            .expect("push");
    }
    // Also remove from the checkout that sync will read.
    let checkout_extra = clone_dir
        .path()
        .join("sync-t3")
        .join("docs")
        .join("extra.md");
    if checkout_extra.exists() {
        fs::remove_file(&checkout_extra).expect("remove extra.md from checkout");
    }

    unsafe {
        std::env::remove_var("POLYDOCS_OFFLINE");
    }

    SyncLibraryUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(SyncLibraryInput {
        library_name: Some("sync-t3".to_string()),
        force: true,
        no_embed: false,
    })
    .await
    .expect("sync must succeed");

    let extra_after_sync = doc_count_for_path(&infra, "sync-t3", "extra.md").await;
    assert_eq!(
        extra_after_sync, 0,
        "extra.md chunks must be removed after sync (BUG1 delete key fix); got {extra_after_sync}"
    );

    let guide_after_sync = doc_count_for_path(&infra, "sync-t3", "guide.md").await;
    assert!(
        guide_after_sync >= 1,
        "guide.md must remain indexed after sync"
    );

    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// T4: sync leaves no stale chunks when file shrinks
// ─────────────────────────────────────────────────────────────────────────────

/// T4: When a file that previously produced N chunks is re-synced and now
/// produces M < N chunks, only M rows must remain in the documents table for
/// that path (delete-before-write, BUG3).
#[tokio::test]
async fn sync_shrink_leaves_no_stale_chunks() {
    let env_dir = tempfile::tempdir().expect("env tempdir");
    unsafe {
        std::env::set_var("XDG_DATA_HOME", env_dir.path());
        std::env::set_var("POLYDOCS_OFFLINE", "1");
    }

    let repo_dir = tempfile::tempdir().expect("repo tempdir");
    let db_dir = tempfile::tempdir().expect("db tempdir");
    let clone_dir = tempfile::tempdir().expect("clone tempdir");

    // Build a large file that will produce >= 2 chunks (600+ unique words
    // exceeds the 512 token_cap even without heading-based splitting).
    let large_content = {
        let words: String = (0..600)
            .map(|i| format!("word{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("# Large\n\n{words}\n")
    };

    let (remote_path, work_path) = init_repo(repo_dir.path(), &[("docs/large.md", &large_content)]);
    let remote_str = remote_path.to_str().expect("remote path").to_string();

    let infra = Infrastructure::build(Some(&db_dir.path().join("polydocs.db")))
        .expect("build infrastructure");
    let embedder = Arc::new(infra.ensure_embedder().await);

    AddLibraryManualUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(
        AddLibraryInput {
            library_identifier: Some("sync-t4".to_string()),
            preset_name: None,
            url: Some(FAKE_URL.to_string()),
            branch: Some("main".to_string()),
            docs_path: Some("docs".to_string()),
            base_url: None,
            version: Some("sync-t4".to_string()),
            extensions: Some(vec!["md".to_string()]),
            no_embed: false,
        },
        &*infra.preset_registry,
        true,
        false,
    )
    .await
    .expect("add must succeed");

    let chunks_after_add = doc_count_for_path(&infra, "sync-t4", "large.md").await;
    assert!(
        chunks_after_add >= 2,
        "large.md must produce >= 2 chunks for this test to be meaningful; got {chunks_after_add}"
    );

    // Replace large.md with a tiny file (1 chunk), push, and update checkout.
    {
        let repo = Repository::open(&work_path).expect("open work repo");
        write_file(&work_path, "docs/large.md", "# Tiny\n\nShort.\n");
        commit_all(&repo, "shrink large.md");
        let mut remote = repo.find_remote("origin").expect("remote");
        remote
            .push(&["+refs/heads/main:refs/heads/main"], None)
            .expect("push");
    }
    // Update the checkout that sync reads.
    let checkout_large = clone_dir
        .path()
        .join("sync-t4")
        .join("docs")
        .join("large.md");
    if checkout_large.parent().is_some() && checkout_large.parent().unwrap().exists() {
        fs::write(&checkout_large, "# Tiny\n\nShort.\n").expect("update checkout large.md");
    }

    unsafe {
        std::env::remove_var("POLYDOCS_OFFLINE");
    }

    SyncLibraryUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(SyncLibraryInput {
        library_name: Some("sync-t4".to_string()),
        force: true,
        no_embed: false,
    })
    .await
    .expect("sync must succeed");

    let chunks_after_sync = doc_count_for_path(&infra, "sync-t4", "large.md").await;
    assert_eq!(
        chunks_after_sync, 1,
        "after shrink sync, only 1 chunk must remain (BUG3 delete-before-write); \
         chunks_after_add={chunks_after_add}, chunks_after_sync={chunks_after_sync}"
    );

    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// T5: INCREMENTAL (force = false) sync re-indexes a changed file
// ─────────────────────────────────────────────────────────────────────────────

/// T5: With `force = false` and a `last_synced_sha` already recorded, sync takes
/// the diff path (`Cloner::diff_paths(old_sha, new_sha)`) instead of the
/// full-rebuild path. The changed file must be re-indexed with its NEW content,
/// NOT misclassified as deleted.
///
/// Regression guard for the path-namespace bug: `diff_paths` returns git's
/// repo-root-relative delta paths ("docs/guide.md"). `partition_changed_paths`
/// joins `docs_dir` ("<clone>/docs") with each path, so a repo-relative path
/// yields the nonexistent "<clone>/docs/docs/guide.md" → every changed file is
/// classified as deleted, `added_chunk_count` is 0, and stale content survives.
/// The fix strips the docs_path prefix in `diff_paths` so callers receive
/// docs-dir-relative paths ("guide.md"), matching the full-rebuild branch.
///
/// This is the only test that exercises diff-mode end-to-end; the T2/T3/T4
/// tests all use `force = true`, which bypasses `diff_paths` entirely.
#[tokio::test]
async fn sync_incremental_reindexes_changed_file_with_new_content() {
    let env_dir = tempfile::tempdir().expect("env tempdir");
    unsafe {
        std::env::set_var("XDG_DATA_HOME", env_dir.path());
        std::env::set_var("POLYDOCS_OFFLINE", "1");
    }

    let repo_dir = tempfile::tempdir().expect("repo tempdir");
    let db_dir = tempfile::tempdir().expect("db tempdir");
    let clone_dir = tempfile::tempdir().expect("clone tempdir");

    let (remote_path, work_path) = init_repo(
        repo_dir.path(),
        &[("docs/guide.md", "# Guide\n\nOriginal alpha content.\n")],
    );
    let remote_str = remote_path.to_str().expect("remote path").to_string();

    let infra = Infrastructure::build(Some(&db_dir.path().join("polydocs.db")))
        .expect("build infrastructure");
    let embedder = Arc::new(infra.ensure_embedder().await);

    // Initial add — records last_synced_sha = sha1 and indexes the original file.
    AddLibraryManualUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(
        AddLibraryInput {
            library_identifier: Some("sync-t5".to_string()),
            preset_name: None,
            url: Some(FAKE_URL.to_string()),
            branch: Some("main".to_string()),
            docs_path: Some("docs".to_string()),
            base_url: None,
            version: Some("sync-t5".to_string()),
            extensions: Some(vec!["md".to_string()]),
            no_embed: false,
        },
        &*infra.preset_registry,
        true,
        false,
    )
    .await
    .expect("add must succeed");

    assert!(
        path_content_contains(&infra, "sync-t5", "guide.md", "alpha").await,
        "add must index the original 'alpha' content"
    );

    // Second commit: modify guide.md (a Modified delta, not Added/Deleted), push,
    // and mirror the change into the local checkout sync reads.
    {
        let repo = Repository::open(&work_path).expect("open work repo");
        write_file(
            &work_path,
            "docs/guide.md",
            "# Guide\n\nUpdated bravo content.\n",
        );
        commit_all(&repo, "update guide.md");
        let mut remote = repo.find_remote("origin").expect("remote");
        remote
            .push(&["+refs/heads/main:refs/heads/main"], None)
            .expect("push");
    }
    let checkout_guide = clone_dir
        .path()
        .join("sync-t5")
        .join("docs")
        .join("guide.md");
    if checkout_guide.parent().is_some_and(Path::exists) {
        fs::write(&checkout_guide, "# Guide\n\nUpdated bravo content.\n")
            .expect("update checkout guide.md");
    }

    unsafe {
        std::env::remove_var("POLYDOCS_OFFLINE");
    }

    // Incremental sync: force = false drives the diff_paths code path.
    let output = SyncLibraryUseCase::new(
        Arc::clone(&infra.unit_of_work),
        Arc::new(Git2Cloner::new(None).with_url_rewrite(FAKE_URL, &remote_str)),
        Arc::clone(&infra.parser_registry),
        Arc::clone(&embedder),
        Arc::clone(&infra.doc_store),
        clone_dir.path().to_path_buf(),
        Arc::clone(&infra.git_client) as Arc<dyn GitClient>,
    )
    .execute(SyncLibraryInput {
        library_name: Some("sync-t5".to_string()),
        force: false,
        no_embed: false,
    })
    .await
    .expect("incremental sync must succeed");

    let result = &output.synced_libraries[0];
    assert!(
        result.added_chunk_count >= 1,
        "incremental sync must re-index the modified file (path-namespace fix); \
         got added_chunk_count={}, removed_file_count={}",
        result.added_chunk_count,
        result.removed_file_count
    );
    assert_eq!(
        result.removed_file_count, 0,
        "the modified file must NOT be classified as deleted; \
         got removed_file_count={}",
        result.removed_file_count
    );
    assert!(
        path_content_contains(&infra, "sync-t5", "guide.md", "bravo").await,
        "the new 'bravo' content must be indexed after incremental sync"
    );
    assert!(
        !path_content_contains(&infra, "sync-t5", "guide.md", "alpha").await,
        "the stale 'alpha' content must be gone after incremental sync"
    );

    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
}
