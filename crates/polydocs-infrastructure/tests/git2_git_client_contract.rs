use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use chrono::{DateTime, Utc};
use git2::{IndexAddOption, Oid, Repository, Signature, Time};
use polydocs_domain::{
    BaseUrl, BlameEntry, BlameLineInfo, CommitSha, DocStore, DocsPath, GitClient, GitClientError,
    Library, LibraryIdentifier, LibraryName,
};
use polydocs_infrastructure::{
    dal::{SqliteDocStore, connection::open_connection},
    git::Git2GitClient,
};
use tempfile::TempDir;
use tokio::sync::Mutex;

struct GitFixture {
    temp: TempDir,
    repo_path: PathBuf,
    first: CommitSha,
    second: CommitSha,
    third: CommitSha,
}

impl GitFixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let repo_path = temp.path().join("repo");
        fs::create_dir_all(&repo_path).expect("repo dir");
        let repo = Repository::init(&repo_path).expect("init repo");

        write_file(&repo_path, "docs/guide.md", "alpha\nbeta\n");
        write_file(&repo_path, "src/lib.rs", "pub fn first() {}\n");
        let first = commit_all(&repo, "first", 1_700_000_000);

        write_file(&repo_path, "docs/guide.md", "alpha\nbeta changed\ngamma\n");
        let second = commit_all(&repo, "second", 1_700_086_400);

        write_file(&repo_path, "src/lib.rs", "pub fn second() {}\n");
        let third = commit_all(&repo, "third", 1_700_172_800);

        Self {
            temp,
            repo_path,
            first: CommitSha::new(first.to_string()).expect("first sha"),
            second: CommitSha::new(second.to_string()).expect("second sha"),
            third: CommitSha::new(third.to_string()).expect("third sha"),
        }
    }
}

#[tokio::test]
async fn git_client_blames_file_and_persists_result_to_db() {
    let fixture = GitFixture::new();
    let (store, client, library, path) = sqlite_backed_client(fixture.temp.path()).await;

    let entry = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("blame entry");

    assert_eq!(entry.commit_sha, fixture.third);
    assert_eq!(entry.blame_lines.get(&1).unwrap().sha, fixture.first);
    assert_eq!(entry.blame_lines.get(&2).unwrap().sha, fixture.second);
    assert_eq!(entry.blame_lines.get(&3).unwrap().sha, fixture.second);

    let persisted = store
        .get_blame_entry(&library, &path, &fixture.third)
        .await
        .expect("query blame")
        .expect("persisted blame");
    assert_eq!(persisted.blame_lines, entry.blame_lines);

    let row_count: i64 = store
        .connection()
        .lock()
        .await
        .query_row("SELECT COUNT(*) FROM blame_cache", [], |row| row.get(0))
        .expect("blame_cache row count");
    assert!(
        row_count >= 1,
        "blame_cache should have at least one row after blame, got {row_count}"
    );
}

#[tokio::test]
async fn git_client_lru_cache_hit_skips_db_and_git_access() {
    let fixture = GitFixture::new();
    let (store, client, library, path) = sqlite_backed_client(fixture.temp.path()).await;

    let first = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("first blame");
    store
        .gc_blame_cache(&library, &path, &CommitSha::new("abcdef0").unwrap())
        .await
        .expect("clear persisted cache");

    let cached = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("cached blame");
    assert_eq!(cached, first);
}

#[tokio::test]
async fn git_client_lru_cache_key_includes_repo_head() {
    let fixture = GitFixture::new();
    let (_store, client, library, path) = sqlite_backed_client(fixture.temp.path()).await;

    let cached = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("cached blame");
    assert_eq!(cached.commit_sha, fixture.third);

    let repo = Repository::open(&fixture.repo_path).expect("repo");
    write_file(
        &fixture.repo_path,
        path.as_str(),
        "alpha\nbeta changed\ngamma\nfourth\n",
    );
    let fourth =
        CommitSha::new(commit_all(&repo, "fourth", 1_700_259_200).to_string()).expect("fourth sha");

    let refreshed = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("refreshed blame");

    assert_eq!(refreshed.commit_sha, fourth);
    assert_eq!(refreshed.blame_lines.get(&4).unwrap().sha, fourth);
}

#[tokio::test]
async fn git_client_counts_commits_behind_with_docs_path_filter() {
    let fixture = GitFixture::new();
    let (_store, client, _library, _path) = sqlite_backed_client(fixture.temp.path()).await;
    let docs_path = DocsPath::new("docs").unwrap();
    let src_path = DocsPath::new("src").unwrap();

    let docs_count = client
        .log_commits_behind(
            &fixture.repo_path,
            &fixture.first,
            &fixture.third,
            &docs_path,
        )
        .await
        .expect("docs count");
    let src_count = client
        .log_commits_behind(
            &fixture.repo_path,
            &fixture.first,
            &fixture.third,
            &src_path,
        )
        .await
        .expect("src count");

    assert_eq!(docs_count, 1);
    assert_eq!(src_count, 1);
}

#[tokio::test]
async fn git_client_counts_extensionless_file_path_filter() {
    let temp = tempfile::tempdir().expect("tempdir");
    let repo_path = temp.path().join("repo");
    fs::create_dir_all(&repo_path).expect("repo dir");
    let repo = Repository::init(&repo_path).expect("init repo");
    write_file(&repo_path, "README", "first\n");
    let first =
        CommitSha::new(commit_all(&repo, "first", 1_700_000_000).to_string()).expect("first sha");
    write_file(&repo_path, "README", "second\n");
    let second =
        CommitSha::new(commit_all(&repo, "second", 1_700_086_400).to_string()).expect("second sha");
    let (_store, client, _library, _path) = sqlite_backed_client(temp.path()).await;
    let readme = DocsPath::new("README").unwrap();

    let count = client
        .log_commits_behind(&repo_path, &first, &second, &readme)
        .await
        .expect("README count");

    assert_eq!(count, 1);
}

#[tokio::test]
async fn git_client_uses_persisted_db_cache_before_running_blame() {
    let fixture = GitFixture::new();
    let (store, client, library, path) = sqlite_backed_client(fixture.temp.path()).await;
    let sentinel_time = DateTime::<Utc>::from_timestamp(1_600_000_000, 0).unwrap();
    let sentinel = BlameEntry::new(
        library.clone(),
        path.clone(),
        fixture.third.clone(),
        HashMap::from([(
            1,
            BlameLineInfo::new(CommitSha::new("abcdef0").unwrap(), sentinel_time),
        )]),
        sentinel_time,
    );
    store
        .upsert_blame_entry(&sentinel)
        .await
        .expect("seed cache");

    let entry = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("db cached blame");

    assert_eq!(entry.blame_lines, sentinel.blame_lines);
}

#[tokio::test]
async fn git_client_maps_missing_file_to_not_found() {
    let fixture = GitFixture::new();
    let (_store, client, library, _path) = sqlite_backed_client(fixture.temp.path()).await;
    let missing = DocsPath::new("docs/missing.md").unwrap();

    let error = client
        .blame(&fixture.repo_path, &library, &missing)
        .await
        .expect_err("missing file");

    assert!(matches!(error, GitClientError::NotFound));
}

#[tokio::test]
async fn git_client_timeout_fallback_records_metrics_event() {
    let fixture = GitFixture::new();
    let (store, _client, library, path) = sqlite_backed_client(fixture.temp.path()).await;
    let connection = Arc::new(Mutex::new(
        open_connection(&fixture.temp.path().join("metrics.db")).expect("metrics db"),
    ));
    let client = Git2GitClient::from_sqlite_doc_store(store.clone())
        .with_metrics_connection(connection.clone())
        .with_blame_timeout(Duration::ZERO)
        .with_blame_retry_delay(Duration::ZERO);

    let entry = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("fallback blame");

    assert_eq!(entry.commit_sha, fixture.third);
    assert!(
        entry
            .blame_lines
            .values()
            .all(|line| line.sha == fixture.second)
    );

    let conn = connection.lock().await;
    let recorded: (String, String, String, String) = conn
        .query_row(
            "SELECT event_type, status, error_kind, detail FROM metrics_events",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("metrics row");
    assert_eq!(
        recorded,
        (
            "index".to_string(),
            "fallback".to_string(),
            "blame_timeout".to_string(),
            path.as_str().to_string()
        )
    );
}

#[tokio::test]
async fn git_client_timeout_fallback_survives_metrics_insert_failure() {
    let fixture = GitFixture::new();
    let (store, _client, library, path) = sqlite_backed_client(fixture.temp.path()).await;
    let connection = Arc::new(Mutex::new(
        rusqlite::Connection::open_in_memory().expect("unmigrated metrics db"),
    ));
    let client = Git2GitClient::from_sqlite_doc_store(store.clone())
        .with_metrics_connection(connection)
        .with_blame_timeout(Duration::ZERO)
        .with_blame_retry_delay(Duration::ZERO);

    let entry = client
        .blame(&fixture.repo_path, &library, &path)
        .await
        .expect("fallback despite metrics failure");

    assert_eq!(entry.commit_sha, fixture.third);
    assert!(
        entry
            .blame_lines
            .values()
            .all(|line| line.sha == fixture.second)
    );
}

async fn sqlite_backed_client(
    temp: &Path,
) -> (SqliteDocStore, Git2GitClient, LibraryIdentifier, DocsPath) {
    let connection = Arc::new(Mutex::new(
        open_connection(&temp.join("polydocs.db")).expect("db connection"),
    ));
    let store = SqliteDocStore::new(connection);
    let library = LibraryIdentifier::new("nextjs").unwrap();
    let path = DocsPath::new("docs/guide.md").unwrap();
    store
        .upsert_library(&Library::new(
            library.clone(),
            LibraryName::new("Next.js").unwrap(),
            BaseUrl::new("https://example.com/nextjs.git").unwrap(),
            "main".to_string(),
            DocsPath::new("docs").unwrap(),
            BaseUrl::new("https://example.com/docs").unwrap(),
        ))
        .await
        .expect("library");
    let client = Git2GitClient::from_sqlite_doc_store(store.clone());
    (store, client, library, path)
}

fn write_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
    fs::write(path, content).expect("write file");
}

fn commit_all(repo: &Repository, message: &str, timestamp: i64) -> Oid {
    let mut index = repo.index().expect("index");
    index
        .add_all(["*"], IndexAddOption::DEFAULT, None)
        .expect("add all");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("tree");
    let signature = Signature::new(
        "Polydocs Test",
        "polydocs@example.com",
        &Time::new(timestamp, 0),
    )
    .expect("signature");
    let parent = repo
        .head()
        .ok()
        .and_then(|head| head.target())
        .map(|oid| repo.find_commit(oid).expect("parent commit"));
    let parent_refs = parent.iter().collect::<Vec<_>>();
    let oid = repo
        .commit(
            Some("refs/heads/main"),
            &signature,
            &signature,
            message,
            &tree,
            &parent_refs,
        )
        .expect("commit");
    repo.set_head("refs/heads/main").expect("set head");
    oid
}
