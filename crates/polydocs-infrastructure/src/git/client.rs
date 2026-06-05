use std::{
    collections::{BTreeSet, HashMap},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use git2::{BlameOptions, DiffOptions, Oid, Repository, Tree};
use lru::LruCache;
use polydocs_domain::{
    BlameEntry, BlameLineInfo, CommitSha, DocStore, DocsPath, GitClient, GitClientError,
    LibraryIdentifier,
};
use rusqlite::params;
use tokio::{sync::Mutex, task, time};

use crate::dal::SqliteDocStore;

const BLAME_TIMEOUT_SECONDS: u64 = 10;
const LRU_CAPACITY: usize = 1000;
const BLAME_RETRY_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct Git2GitClient {
    doc_store: Arc<dyn DocStore>,
    cache: Arc<Mutex<LruCache<BlameCacheKey, BlameEntry>>>,
    metrics_connection: Option<Arc<Mutex<rusqlite::Connection>>>,
    blame_timeout: Duration,
    blame_retry_delay: Duration,
}

impl Git2GitClient {
    fn new(doc_store: Arc<dyn DocStore>) -> Self {
        Self {
            doc_store,
            cache: Arc::new(Mutex::new(LruCache::new(
                NonZeroUsize::new(LRU_CAPACITY).expect("non-zero LRU capacity"),
            ))),
            metrics_connection: None,
            blame_timeout: Duration::from_secs(BLAME_TIMEOUT_SECONDS),
            blame_retry_delay: BLAME_RETRY_DELAY,
        }
    }

    pub fn from_sqlite_doc_store(doc_store: SqliteDocStore) -> Self {
        let connection = doc_store.connection();
        Self::new(Arc::new(doc_store)).with_metrics_connection(connection)
    }

    pub fn with_metrics_connection(mut self, connection: Arc<Mutex<rusqlite::Connection>>) -> Self {
        self.metrics_connection = Some(connection);
        self
    }

    pub fn with_blame_timeout(mut self, timeout: Duration) -> Self {
        self.blame_timeout = timeout;
        self
    }

    pub fn with_blame_retry_delay(mut self, retry_delay: Duration) -> Self {
        self.blame_retry_delay = retry_delay;
        self
    }

    pub async fn invalidate_blame_cache(
        &self,
        repo_path: &Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
        commit_sha: &CommitSha,
    ) {
        self.cache.lock().await.pop(&BlameCacheKey::new(
            repo_path, library, file_path, commit_sha,
        ));
    }

    pub async fn clear_blame_cache(&self) {
        self.cache.lock().await.clear();
    }
}

#[async_trait]
impl GitClient for Git2GitClient {
    async fn blame(
        &self,
        repo_path: &Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError> {
        let head_sha = head_sha(repo_path).await?;
        let cache_key = BlameCacheKey::new(repo_path, library, file_path, &head_sha);
        if let Some(entry) = self.cache.lock().await.get(&cache_key).cloned() {
            return Ok(entry);
        }

        if let Some(entry) = self
            .doc_store
            .get_blame_entry(library, file_path, &head_sha)
            .await
            .map_err(doc_store_error)?
        {
            self.cache.lock().await.put(cache_key, entry.clone());
            return Ok(entry);
        }

        let result = run_blame_with_retry(
            repo_path,
            library,
            file_path,
            &head_sha,
            self.blame_timeout,
            self.blame_retry_delay,
        )
        .await;
        let entry = match result {
            Ok(entry) => entry,
            Err(GitClientError::Timeout { .. }) => {
                self.record_fallback_metric(library, file_path, self.blame_timeout)
                    .await;
                fallback_blame(repo_path, library, file_path, &head_sha).await?
            }
            Err(error) => return Err(error),
        };

        if let Err(error) = self.doc_store.upsert_blame_entry(&entry).await {
            eprintln!(
                "warn: blame cache write failed for '{}/{}': {}; blame value still applied",
                entry.library.as_str(),
                entry.file_path.as_str(),
                error,
            );
        }
        self.cache.lock().await.put(cache_key, entry.clone());
        Ok(entry)
    }

    async fn log_commits_behind(
        &self,
        repo_path: &Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<u64, GitClientError> {
        let repo_path = repo_path.to_path_buf();
        let from_sha = from_sha.as_str().to_string();
        let to_sha = to_sha.as_str().to_string();
        let docs_path = normalize_docs_path(docs_path.as_str());
        task::spawn_blocking(move || {
            log_commits_behind_blocking(&repo_path, &from_sha, &to_sha, &docs_path)
        })
        .await
        .map_err(|err| GitClientError::Operation(err.to_string()))?
    }
}

impl Git2GitClient {
    async fn record_fallback_metric(
        &self,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
        blame_timeout: Duration,
    ) {
        if let Some(connection) = &self.metrics_connection {
            let conn = connection.lock().await;
            let _ = conn.execute(
                "INSERT INTO metrics_events (event_type, library, latency_ms, status, error_kind, detail)
                 VALUES ('index', ?1, ?2, 'fallback', 'blame_timeout', ?3)",
                params![
                    library.as_str(),
                    blame_timeout.as_millis().min(i64::MAX as u128) as i64,
                    file_path.as_str()
                ],
            );
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BlameCacheKey {
    repo_path: PathBuf,
    library: String,
    file_path: String,
    commit_sha: String,
}

impl BlameCacheKey {
    fn new(
        repo_path: &Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
        commit_sha: &CommitSha,
    ) -> Self {
        Self {
            repo_path: repo_path.to_path_buf(),
            library: library.as_str().to_string(),
            file_path: file_path.as_str().to_string(),
            commit_sha: commit_sha.as_str().to_string(),
        }
    }
}

async fn head_sha(repo_path: &Path) -> Result<CommitSha, GitClientError> {
    let repo_path = repo_path.to_path_buf();
    task::spawn_blocking(move || {
        let repo = Repository::open(&repo_path).map_err(map_git_error)?;
        let commit = repo
            .head()
            .and_then(|head| head.peel_to_commit())
            .map_err(map_git_error)?;
        CommitSha::new(commit.id().to_string())
            .map_err(|err| GitClientError::Operation(err.to_string()))
    })
    .await
    .map_err(|err| GitClientError::Operation(err.to_string()))?
}

async fn run_blame(
    repo_path: &Path,
    library: &LibraryIdentifier,
    file_path: &DocsPath,
    head_sha: &CommitSha,
    timeout: Duration,
) -> Result<BlameEntry, GitClientError> {
    if timeout.is_zero() {
        return Err(GitClientError::Timeout { seconds: 0 });
    }

    let repo_path = repo_path.to_path_buf();
    let library = library.clone();
    let file_path = file_path.clone();
    let head_sha = head_sha.clone();
    match time::timeout(
        timeout,
        task::spawn_blocking(move || blame_blocking(&repo_path, &library, &file_path, &head_sha)),
    )
    .await
    {
        Ok(join_result) => join_result.map_err(|err| GitClientError::Operation(err.to_string()))?,
        Err(_) => Err(GitClientError::Timeout {
            seconds: timeout.as_secs(),
        }),
    }
}

async fn run_blame_with_retry(
    repo_path: &Path,
    library: &LibraryIdentifier,
    file_path: &DocsPath,
    head_sha: &CommitSha,
    timeout: Duration,
    retry_delay: Duration,
) -> Result<BlameEntry, GitClientError> {
    let first = run_blame(repo_path, library, file_path, head_sha, timeout).await;
    if !matches!(first, Err(GitClientError::Timeout { .. })) {
        return first;
    }

    time::sleep(retry_delay).await;
    run_blame(repo_path, library, file_path, head_sha, timeout).await
}

fn blame_blocking(
    repo_path: &Path,
    library: &LibraryIdentifier,
    file_path: &DocsPath,
    head_sha: &CommitSha,
) -> Result<BlameEntry, GitClientError> {
    let repo = Repository::open(repo_path).map_err(map_git_error)?;
    let oid = Oid::from_str(head_sha.as_str()).map_err(map_git_error)?;
    let mut options = BlameOptions::new();
    options.newest_commit(oid);
    let blame = repo
        .blame_file(Path::new(file_path.as_str()), Some(&mut options))
        .map_err(map_git_error)?;
    let mut blame_lines = HashMap::new();
    for hunk in blame.iter() {
        let author_time = hunk
            .final_signature()
            .ok_or_else(|| GitClientError::Operation("blame hunk has no signature".into()))
            .and_then(|signature| git_time_to_utc(signature.when()))?;
        let sha = CommitSha::new(hunk.final_commit_id().to_string())
            .map_err(|err| GitClientError::Operation(err.to_string()))?;
        for line in hunk.final_start_line()..(hunk.final_start_line() + hunk.lines_in_hunk()) {
            blame_lines.insert(line as u32, BlameLineInfo::new(sha.clone(), author_time));
        }
    }
    Ok(BlameEntry::new(
        library.clone(),
        file_path.clone(),
        head_sha.clone(),
        blame_lines,
        Utc::now(),
    ))
}

async fn fallback_blame(
    repo_path: &Path,
    library: &LibraryIdentifier,
    file_path: &DocsPath,
    head_sha: &CommitSha,
) -> Result<BlameEntry, GitClientError> {
    let repo_path = repo_path.to_path_buf();
    let library = library.clone();
    let file_path = file_path.clone();
    let head_sha = head_sha.clone();
    task::spawn_blocking(move || {
        fallback_blame_blocking(&repo_path, &library, &file_path, &head_sha)
    })
    .await
    .map_err(|err| GitClientError::Operation(err.to_string()))?
}

fn fallback_blame_blocking(
    repo_path: &Path,
    library: &LibraryIdentifier,
    file_path: &DocsPath,
    head_sha: &CommitSha,
) -> Result<BlameEntry, GitClientError> {
    let repo = Repository::open(repo_path).map_err(map_git_error)?;
    let commit = latest_commit_for_path(&repo, file_path.as_str())?;
    let author_time = commit.author().when();
    let author_time = git_time_to_utc(author_time)?;
    let sha = CommitSha::new(commit.id().to_string())
        .map_err(|err| GitClientError::Operation(err.to_string()))?;
    let line_count = fs_line_count(&repo_path.join(file_path.as_str()))?;
    let blame_lines = (1..=line_count)
        .map(|line| (line, BlameLineInfo::new(sha.clone(), author_time)))
        .collect();
    Ok(BlameEntry::new(
        library.clone(),
        file_path.clone(),
        head_sha.clone(),
        blame_lines,
        Utc::now(),
    ))
}

fn log_commits_behind_blocking(
    repo_path: &Path,
    from_sha: &str,
    to_sha: &str,
    docs_path: &str,
) -> Result<u64, GitClientError> {
    if from_sha == to_sha {
        return Ok(0);
    }

    let repo = Repository::open(repo_path).map_err(map_git_error)?;
    let mut revwalk = repo.revwalk().map_err(map_git_error)?;
    revwalk
        .push_range(&format!("{from_sha}..{to_sha}"))
        .map_err(map_git_error)?;
    let mut commits = BTreeSet::new();
    for oid in revwalk {
        let oid = oid.map_err(map_git_error)?;
        let commit = repo.find_commit(oid).map_err(map_git_error)?;
        if commit_touches_path(&repo, &commit, docs_path)? {
            commits.insert(oid);
        }
    }
    Ok(commits.len() as u64)
}

fn latest_commit_for_path<'repo>(
    repo: &'repo Repository,
    pathspec: &str,
) -> Result<git2::Commit<'repo>, GitClientError> {
    let mut revwalk = repo.revwalk().map_err(map_git_error)?;
    revwalk.push_head().map_err(map_git_error)?;
    for oid in revwalk {
        let oid = oid.map_err(map_git_error)?;
        let commit = repo.find_commit(oid).map_err(map_git_error)?;
        if commit_touches_path(repo, &commit, pathspec)? {
            return Ok(commit);
        }
    }
    Err(GitClientError::NotFound)
}

fn commit_touches_path(
    repo: &Repository,
    commit: &git2::Commit<'_>,
    pathspec: &str,
) -> Result<bool, GitClientError> {
    let new_tree = commit.tree().map_err(map_git_error)?;
    if commit.parent_count() == 0 {
        return tree_diff_has_path(repo, None, &new_tree, pathspec);
    }
    for parent_index in 0..commit.parent_count() {
        let parent = commit.parent(parent_index).map_err(map_git_error)?;
        let old_tree = parent.tree().map_err(map_git_error)?;
        if tree_diff_has_path(repo, Some(&old_tree), &new_tree, pathspec)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn tree_diff_has_path(
    repo: &Repository,
    old_tree: Option<&Tree<'_>>,
    new_tree: &Tree<'_>,
    pathspec: &str,
) -> Result<bool, GitClientError> {
    let mut options = DiffOptions::new();
    let diff = repo
        .diff_tree_to_tree(old_tree, Some(new_tree), Some(&mut options))
        .map_err(map_git_error)?;
    Ok(diff.deltas().any(|delta| {
        [delta.old_file().path(), delta.new_file().path()]
            .into_iter()
            .flatten()
            .any(|path| path_matches_pathspec(path, pathspec))
    }))
}

fn fs_line_count(path: &Path) -> Result<u32, GitClientError> {
    let text =
        std::fs::read_to_string(path).map_err(|err| GitClientError::Operation(err.to_string()))?;
    Ok(text.lines().count() as u32)
}

fn git_time_to_utc(time: git2::Time) -> Result<DateTime<Utc>, GitClientError> {
    DateTime::<Utc>::from_timestamp(time.seconds(), 0)
        .ok_or_else(|| GitClientError::Operation("git timestamp out of range".into()))
}

fn normalize_docs_path(docs_path: &str) -> String {
    docs_path.trim_matches('/').to_string()
}

fn path_matches_pathspec(path: &Path, pathspec: &str) -> bool {
    let normalized = normalize_docs_path(pathspec);
    if normalized.is_empty() {
        return true;
    }
    path == Path::new(&normalized) || path.starts_with(&normalized)
}

fn doc_store_error(error: polydocs_domain::DocStoreError) -> GitClientError {
    GitClientError::Operation(error.to_string())
}

fn map_git_error(error: git2::Error) -> GitClientError {
    match error.code() {
        git2::ErrorCode::Auth => GitClientError::AuthenticationFailed,
        git2::ErrorCode::NotFound => GitClientError::NotFound,
        git2::ErrorCode::Timeout => GitClientError::Timeout {
            seconds: BLAME_TIMEOUT_SECONDS,
        },
        _ => GitClientError::Operation(error.message().to_string()),
    }
}
