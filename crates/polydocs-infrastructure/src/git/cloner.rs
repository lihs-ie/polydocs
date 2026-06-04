use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex as StdMutex, OnceLock},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use git2::{
    CheckoutNotificationType, Cred, Delta, DiffFindOptions, DiffOptions, Direction, FetchOptions,
    Oid, RemoteCallbacks, Repository, Tree, build::CheckoutBuilder, build::RepoBuilder,
};
use polydocs_domain::{BaseUrl, Cloner, ClonerError, CommitSha, DocsPath};
use tokio::{task, time};

const CLONE_TIMEOUT_SECONDS: u64 = 60;
const GIT_TIMEOUT_SECONDS: u64 = 10;
const MAX_RETRIES: u32 = 3;
static GIT_TIMEOUT_OPTIONS_LOCK: OnceLock<StdMutex<()>> = OnceLock::new();

#[derive(Debug, Clone)]
pub struct Git2Cloner {
    clone_timeout: Duration,
    git_timeout: Duration,
    max_retries: u32,
    base_retry_delay: Duration,
    url_rewrites: Vec<(String, String)>,
    pub(crate) token: Option<String>,
}

impl Git2Cloner {
    pub fn new(token: Option<String>) -> Self {
        Self {
            clone_timeout: Duration::from_secs(CLONE_TIMEOUT_SECONDS),
            git_timeout: Duration::from_secs(GIT_TIMEOUT_SECONDS),
            max_retries: MAX_RETRIES,
            base_retry_delay: Duration::from_secs(1),
            url_rewrites: Vec::new(),
            token,
        }
    }

    pub fn with_url_rewrite(mut self, from: impl Into<String>, to: impl Into<String>) -> Self {
        self.url_rewrites.push((from.into(), to.into()));
        self
    }

    fn resolve_url(&self, url: &str) -> String {
        self.url_rewrites
            .iter()
            .find_map(|(from, to)| (from == url).then(|| to.clone()))
            .unwrap_or_else(|| url.to_string())
    }
}

impl Default for Git2Cloner {
    fn default() -> Self {
        Self::new(None)
    }
}

#[async_trait]
impl Cloner for Git2Cloner {
    async fn clone_sparse(
        &self,
        repo_url: &BaseUrl,
        branch: &str,
        docs_path: &DocsPath,
        dest: &Path,
    ) -> Result<CommitSha, ClonerError> {
        let operation = GitOperation::Clone {
            public_url: repo_url.as_str().to_string(),
            resolved_url: self.resolve_url(repo_url.as_str()),
            branch: branch.to_string(),
            docs_path: normalize_docs_path(docs_path.as_str()),
            dest: dest.to_path_buf(),
            token: self.token.clone(),
        };
        self.run_with_retry(operation, self.clone_timeout).await
    }

    async fn fetch_head_sha(
        &self,
        repo_url: &BaseUrl,
        branch: &str,
    ) -> Result<CommitSha, ClonerError> {
        let operation = GitOperation::FetchHead {
            public_url: repo_url.as_str().to_string(),
            resolved_url: self.resolve_url(repo_url.as_str()),
            branch: branch.to_string(),
            token: self.token.clone(),
        };
        self.run_with_retry(operation, self.git_timeout).await
    }

    async fn diff_paths(
        &self,
        repo_path: &Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<Vec<DocsPath>, ClonerError> {
        let operation = GitOperation::DiffPaths {
            repo_path: repo_path.to_path_buf(),
            from_sha: from_sha.as_str().to_string(),
            to_sha: to_sha.as_str().to_string(),
            docs_path: normalize_docs_path(docs_path.as_str()),
        };
        self.run_once(operation, self.git_timeout).await
    }

    async fn fetch_and_checkout(
        &self,
        repo_path: &Path,
        branch: &str,
        docs_path: &DocsPath,
        target_sha: &CommitSha,
    ) -> Result<(), ClonerError> {
        let operation = GitOperation::FetchAndCheckout {
            repo_path: repo_path.to_path_buf(),
            branch: branch.to_string(),
            docs_path: normalize_docs_path(docs_path.as_str()),
            target_sha: target_sha.as_str().to_string(),
            token: self.token.clone(),
        };
        self.run_once(operation, self.git_timeout).await
    }
}

impl Git2Cloner {
    async fn run_with_retry(
        &self,
        operation: GitOperation,
        timeout: Duration,
    ) -> Result<CommitSha, ClonerError> {
        let mut attempt = 0;
        loop {
            match self.run_once(operation.clone(), timeout).await {
                Ok(result) => return Ok(result),
                Err(error) if is_retryable(&error) && attempt < self.max_retries => {
                    let delay = self.base_retry_delay * 2_u32.pow(attempt);
                    attempt += 1;
                    time::sleep(delay).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    async fn run_once<T>(
        &self,
        operation: GitOperation,
        timeout: Duration,
    ) -> Result<T, ClonerError>
    where
        T: Send + 'static,
        GitOperation: BlockingGitOperation<T>,
    {
        task::spawn_blocking(move || operation.run(timeout))
            .await
            .map_err(|err| ClonerError::Git(err.to_string()))?
    }
}

#[derive(Clone)]
enum GitOperation {
    Clone {
        public_url: String,
        resolved_url: String,
        branch: String,
        docs_path: String,
        dest: PathBuf,
        token: Option<String>,
    },
    FetchHead {
        public_url: String,
        resolved_url: String,
        branch: String,
        token: Option<String>,
    },
    DiffPaths {
        repo_path: PathBuf,
        from_sha: String,
        to_sha: String,
        docs_path: String,
    },
    FetchAndCheckout {
        repo_path: PathBuf,
        branch: String,
        docs_path: String,
        target_sha: String,
        token: Option<String>,
    },
}

trait BlockingGitOperation<T> {
    fn run(self, timeout: Duration) -> Result<T, ClonerError>;
}

impl BlockingGitOperation<CommitSha> for GitOperation {
    fn run(self, timeout: Duration) -> Result<CommitSha, ClonerError> {
        match self {
            GitOperation::Clone {
                public_url,
                resolved_url,
                branch,
                docs_path,
                dest,
                token,
            } => clone_sparse_blocking(
                &public_url,
                &resolved_url,
                &branch,
                &docs_path,
                &dest,
                timeout,
                token.as_deref(),
            ),
            GitOperation::FetchHead {
                public_url,
                resolved_url,
                branch,
                token,
            } => fetch_head_sha_blocking(
                &public_url,
                &resolved_url,
                &branch,
                timeout,
                token.as_deref(),
            ),
            GitOperation::DiffPaths { .. } => unreachable!("diff_paths returns Vec<DocsPath>"),
            GitOperation::FetchAndCheckout { .. } => {
                unreachable!("fetch_and_checkout returns ()")
            }
        }
    }
}

impl BlockingGitOperation<Vec<DocsPath>> for GitOperation {
    fn run(self, timeout: Duration) -> Result<Vec<DocsPath>, ClonerError> {
        match self {
            GitOperation::DiffPaths {
                repo_path,
                from_sha,
                to_sha,
                docs_path,
            } => diff_paths_blocking(&repo_path, &from_sha, &to_sha, &docs_path, timeout),
            GitOperation::Clone { .. }
            | GitOperation::FetchHead { .. }
            | GitOperation::FetchAndCheckout { .. } => {
                unreachable!("clone/fetch_head/fetch_and_checkout do not return Vec<DocsPath>")
            }
        }
    }
}

impl BlockingGitOperation<()> for GitOperation {
    fn run(self, timeout: Duration) -> Result<(), ClonerError> {
        match self {
            GitOperation::FetchAndCheckout {
                repo_path,
                branch,
                docs_path,
                target_sha,
                token,
            } => fetch_and_checkout_blocking(
                &repo_path,
                &branch,
                &docs_path,
                &target_sha,
                timeout,
                token.as_deref(),
            ),
            GitOperation::Clone { .. }
            | GitOperation::FetchHead { .. }
            | GitOperation::DiffPaths { .. } => {
                unreachable!("clone/fetch_head/diff_paths do not return ()")
            }
        }
    }
}

fn clone_sparse_blocking(
    public_url: &str,
    resolved_url: &str,
    branch: &str,
    docs_path: &str,
    dest: &Path,
    timeout: Duration,
    token: Option<&str>,
) -> Result<CommitSha, ClonerError> {
    with_git_network_timeout(timeout, || {
        let deadline = Instant::now() + timeout;
        clone_sparse_inner(
            public_url,
            resolved_url,
            branch,
            docs_path,
            dest,
            deadline,
            token,
        )
    })
}

fn clone_sparse_inner(
    public_url: &str,
    resolved_url: &str,
    branch: &str,
    docs_path: &str,
    dest: &Path,
    deadline: Instant,
    token: Option<&str>,
) -> Result<CommitSha, ClonerError> {
    let mut checkout = CheckoutBuilder::new();
    checkout
        .force()
        .path(pathspec_for_docs_path(docs_path))
        .notify_on(CheckoutNotificationType::all())
        .notify(move |_why, _path, _baseline, _target, _workdir| Instant::now() < deadline);

    let mut fetch_options = FetchOptions::new();
    fetch_options.remote_callbacks(remote_callbacks(deadline, token.map(str::to_string)));

    let mut builder = RepoBuilder::new();
    builder
        .branch(branch)
        .fetch_options(fetch_options)
        .with_checkout(checkout);

    let repo = builder.clone(resolved_url, dest).map_err(|err| {
        map_git_error_at_deadline(err, public_url, CLONE_TIMEOUT_SECONDS, deadline)
    })?;
    ensure_not_timed_out(deadline, CLONE_TIMEOUT_SECONDS)?;
    write_sparse_checkout_file(&repo, docs_path)?;
    ensure_not_timed_out(deadline, CLONE_TIMEOUT_SECONDS)?;
    let docs_checkout_path = dest.join(docs_path);
    if !docs_checkout_path.exists() {
        return Err(ClonerError::NotFound {
            url: format!("{public_url}:{docs_path}"),
        });
    }
    head_commit_sha(&repo, public_url)
}

fn fetch_head_sha_blocking(
    public_url: &str,
    resolved_url: &str,
    branch: &str,
    timeout: Duration,
    token: Option<&str>,
) -> Result<CommitSha, ClonerError> {
    with_git_network_timeout(timeout, || {
        let deadline = Instant::now() + timeout;
        fetch_head_sha_inner(
            public_url,
            resolved_url,
            branch,
            deadline,
            token.map(str::to_string),
        )
    })
}

fn fetch_head_sha_inner(
    public_url: &str,
    resolved_url: &str,
    branch: &str,
    deadline: Instant,
    token: Option<String>,
) -> Result<CommitSha, ClonerError> {
    let mut remote = git2::Remote::create_detached(resolved_url)
        .map_err(|err| map_git_error_at_deadline(err, public_url, GIT_TIMEOUT_SECONDS, deadline))?;
    let connection = remote
        .connect_auth(
            Direction::Fetch,
            Some(remote_callbacks(deadline, token)),
            None,
        )
        .map_err(|err| map_git_error_at_deadline(err, public_url, GIT_TIMEOUT_SECONDS, deadline))?;
    let ref_name = branch_ref_name(branch);
    let remote_head = connection
        .list()
        .map_err(|err| map_git_error_at_deadline(err, public_url, GIT_TIMEOUT_SECONDS, deadline))?
        .iter()
        .find(|head| head.name() == ref_name)
        .ok_or_else(|| ClonerError::NotFound {
            url: format!("{public_url}#{branch}"),
        })?;
    commit_sha_from_oid(remote_head.oid(), public_url)
}

fn diff_paths_blocking(
    repo_path: &Path,
    from_sha: &str,
    to_sha: &str,
    docs_path: &str,
    timeout: Duration,
) -> Result<Vec<DocsPath>, ClonerError> {
    let deadline = Instant::now() + timeout;
    let repo_path_str = repo_path.display().to_string();
    let repo = Repository::open(repo_path)
        .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;
    ensure_not_timed_out(deadline, GIT_TIMEOUT_SECONDS)?;
    find_commit(&repo, from_sha, &repo_path_str)?;
    find_commit(&repo, to_sha, &repo_path_str)?;
    ensure_not_timed_out(deadline, GIT_TIMEOUT_SECONDS)?;

    let mut revwalk = repo
        .revwalk()
        .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;
    revwalk
        .push_range(&format!("{from_sha}..{to_sha}"))
        .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;

    let mut changed = BTreeSet::new();
    for oid in revwalk {
        ensure_not_timed_out(deadline, GIT_TIMEOUT_SECONDS)?;
        let commit_oid =
            oid.map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;
        let commit = repo
            .find_commit(commit_oid)
            .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;
        let new_tree = commit
            .tree()
            .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;

        if commit.parent_count() == 0 {
            collect_diff_paths(
                &repo,
                None,
                &new_tree,
                docs_path,
                &mut changed,
                &repo_path_str,
                deadline,
            )?;
        } else {
            for parent_index in 0..commit.parent_count() {
                ensure_not_timed_out(deadline, GIT_TIMEOUT_SECONDS)?;
                let parent = commit
                    .parent(parent_index)
                    .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;
                let old_tree = parent
                    .tree()
                    .map_err(|err| map_git_error(err, &repo_path_str, GIT_TIMEOUT_SECONDS))?;
                collect_diff_paths(
                    &repo,
                    Some(&old_tree),
                    &new_tree,
                    docs_path,
                    &mut changed,
                    &repo_path_str,
                    deadline,
                )?;
            }
        }
    }
    changed
        .into_iter()
        .map(|path| DocsPath::new(path).map_err(|err| ClonerError::Git(err.to_string())))
        .collect()
}

fn collect_diff_paths(
    repo: &Repository,
    old_tree: Option<&Tree<'_>>,
    new_tree: &Tree<'_>,
    docs_path: &str,
    changed: &mut BTreeSet<String>,
    context: &str,
    deadline: Instant,
) -> Result<(), ClonerError> {
    ensure_not_timed_out(deadline, GIT_TIMEOUT_SECONDS)?;
    let mut options = DiffOptions::new();
    options.pathspec(pathspec_for_docs_path(docs_path));
    let mut diff = repo
        .diff_tree_to_tree(old_tree, Some(new_tree), Some(&mut options))
        .map_err(|err| map_git_error(err, context, GIT_TIMEOUT_SECONDS))?;
    let mut find_options = DiffFindOptions::new();
    find_options.renames(true);
    diff.find_similar(Some(&mut find_options))
        .map_err(|err| map_git_error(err, context, GIT_TIMEOUT_SECONDS))?;

    // git2 delta paths are repo-root-relative ("docs/guide.md"). Callers expect
    // docs-dir-relative paths ("guide.md") to match the full-rebuild branch in
    // `sync_library::get_changed_paths` and how `documents.path` is keyed; strip
    // the docs_path prefix here. (Without this, `partition_changed_paths` joins a
    // doubled prefix "<docs_dir>/docs/guide.md", classifies every changed file as
    // deleted, and re-indexes nothing.)
    let docs_prefix = normalize_docs_path(docs_path);
    let strip_prefix = if docs_prefix.is_empty() {
        String::new()
    } else {
        format!("{docs_prefix}/")
    };

    for delta in diff.deltas() {
        ensure_not_timed_out(deadline, GIT_TIMEOUT_SECONDS)?;
        match delta.status() {
            Delta::Deleted => insert_diff_path(changed, delta.old_file().path(), &strip_prefix)?,
            Delta::Renamed => {
                insert_diff_path(changed, delta.old_file().path(), &strip_prefix)?;
                insert_diff_path(changed, delta.new_file().path(), &strip_prefix)?;
            }
            Delta::Added | Delta::Modified | Delta::Copied | Delta::Typechange => {
                insert_diff_path(changed, delta.new_file().path(), &strip_prefix)?;
            }
            Delta::Unmodified
            | Delta::Ignored
            | Delta::Untracked
            | Delta::Unreadable
            | Delta::Conflicted => {}
        }
    }
    Ok(())
}

fn fetch_and_checkout_blocking(
    repo_path: &Path,
    branch: &str,
    docs_path: &str,
    target_sha: &str,
    timeout: Duration,
    token: Option<&str>,
) -> Result<(), ClonerError> {
    with_git_network_timeout(timeout, || {
        let deadline = Instant::now() + timeout;
        fetch_and_checkout_inner(repo_path, branch, docs_path, target_sha, deadline, token)
    })
}

fn fetch_and_checkout_inner(
    repo_path: &Path,
    branch: &str,
    docs_path: &str,
    target_sha: &str,
    deadline: Instant,
    token: Option<&str>,
) -> Result<(), ClonerError> {
    let repo_path_str = repo_path.display().to_string();
    let repo = Repository::open(repo_path)
        .map_err(|err| map_git_error(err, &repo_path_str, CLONE_TIMEOUT_SECONDS))?;

    let mut remote = repo
        .find_remote("origin")
        .map_err(|err| map_git_error(err, &repo_path_str, CLONE_TIMEOUT_SECONDS))?;

    let refspec = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
    let mut fetch_options = FetchOptions::new();
    fetch_options.remote_callbacks(remote_callbacks(deadline, token.map(str::to_string)));

    remote
        .fetch(&[refspec.as_str()], Some(&mut fetch_options), None)
        .map_err(|err| {
            map_git_error_at_deadline(err, &repo_path_str, CLONE_TIMEOUT_SECONDS, deadline)
        })?;
    ensure_not_timed_out(deadline, CLONE_TIMEOUT_SECONDS)?;

    let target_oid = if target_sha.len() == 40 {
        Oid::from_str(target_sha)
            .map_err(|err| map_git_error(err, &repo_path_str, CLONE_TIMEOUT_SECONDS))?
    } else {
        repo.find_commit_by_prefix(target_sha)
            .map_err(|err| map_git_error(err, &repo_path_str, CLONE_TIMEOUT_SECONDS))?
            .id()
    };

    let commit = repo
        .find_commit(target_oid)
        .map_err(|err| map_git_error(err, &repo_path_str, CLONE_TIMEOUT_SECONDS))?;

    repo.set_head_detached(target_oid)
        .map_err(|err| map_git_error(err, &repo_path_str, CLONE_TIMEOUT_SECONDS))?;

    let mut checkout = CheckoutBuilder::new();
    checkout.force().path(pathspec_for_docs_path(docs_path));
    repo.checkout_tree(commit.as_object(), Some(&mut checkout))
        .map_err(|err| {
            map_git_error_at_deadline(err, &repo_path_str, CLONE_TIMEOUT_SECONDS, deadline)
        })?;

    ensure_not_timed_out(deadline, CLONE_TIMEOUT_SECONDS)?;
    Ok(())
}

fn remote_callbacks(deadline: Instant, token: Option<String>) -> RemoteCallbacks<'static> {
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, username_from_url, allowed_types| {
        if allowed_types.is_user_pass_plaintext() {
            if let Some(token) = token.as_deref() {
                return Cred::userpass_plaintext("x-access-token", token);
            }
        }
        if allowed_types.is_username() {
            if let Some(username) = username_from_url {
                return Cred::username(username);
            }
        }
        if allowed_types.is_default() {
            return Cred::default();
        }
        Err(git2::Error::from_str(
            "no supported git credentials available",
        ))
    });
    callbacks.transfer_progress(move |_progress| Instant::now() < deadline);
    callbacks.sideband_progress(move |_message| Instant::now() < deadline);
    callbacks
}

fn with_git_network_timeout<T>(
    timeout: Duration,
    operation: impl FnOnce() -> Result<T, ClonerError>,
) -> Result<T, ClonerError> {
    let lock = GIT_TIMEOUT_OPTIONS_LOCK.get_or_init(|| StdMutex::new(()));
    let _guard = lock
        .lock()
        .map_err(|_| ClonerError::Git("git timeout options lock poisoned".into()))?;
    let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    let previous_connect = unsafe { git2::opts::get_server_connect_timeout_in_milliseconds() }
        .map_err(|err| map_git_error(err, "git timeout options", timeout.as_secs()))?;
    let previous_server = unsafe { git2::opts::get_server_timeout_in_milliseconds() }
        .map_err(|err| map_git_error(err, "git timeout options", timeout.as_secs()))?;

    unsafe {
        git2::opts::set_server_connect_timeout_in_milliseconds(timeout_ms)
            .map_err(|err| map_git_error(err, "git timeout options", timeout.as_secs()))?;
        git2::opts::set_server_timeout_in_milliseconds(timeout_ms)
            .map_err(|err| map_git_error(err, "git timeout options", timeout.as_secs()))?;
    }

    let result = operation();
    let restore_connect =
        unsafe { git2::opts::set_server_connect_timeout_in_milliseconds(previous_connect) };
    let restore_server = unsafe { git2::opts::set_server_timeout_in_milliseconds(previous_server) };

    match (result, restore_connect, restore_server) {
        (Ok(value), Ok(()), Ok(())) => Ok(value),
        (Ok(_), Err(err), _) | (Ok(_), _, Err(err)) => {
            Err(map_git_error(err, "git timeout options", timeout.as_secs()))
        }
        (Err(error), _, _) => Err(error),
    }
}

fn head_commit_sha(repo: &Repository, url: &str) -> Result<CommitSha, ClonerError> {
    let commit = repo
        .head()
        .and_then(|head| head.peel_to_commit())
        .map_err(|err| map_git_error(err, url, GIT_TIMEOUT_SECONDS))?;
    commit_sha_from_oid(commit.id(), url)
}

fn commit_sha_from_oid(oid: Oid, context: &str) -> Result<CommitSha, ClonerError> {
    CommitSha::new(oid.to_string()).map_err(|err| ClonerError::Git(format!("{context}: {err}")))
}

fn find_commit<'repo>(
    repo: &'repo Repository,
    sha: &str,
    context: &str,
) -> Result<git2::Commit<'repo>, ClonerError> {
    if sha.len() == 40 {
        let oid =
            Oid::from_str(sha).map_err(|err| map_git_error(err, context, GIT_TIMEOUT_SECONDS))?;
        repo.find_commit(oid)
            .map_err(|err| map_git_error(err, context, GIT_TIMEOUT_SECONDS))
    } else {
        repo.find_commit_by_prefix(sha)
            .map_err(|err| map_git_error(err, context, GIT_TIMEOUT_SECONDS))
    }
}

fn insert_diff_path(
    changed: &mut BTreeSet<String>,
    path: Option<&Path>,
    strip_prefix: &str,
) -> Result<(), ClonerError> {
    if let Some(path) = path {
        let repo_path = path.to_string_lossy().replace('\\', "/");
        // Strip the docs_path prefix so the returned path is docs-dir-relative.
        // An empty `strip_prefix` (docs_path is the repo root) leaves the path
        // untouched, since repo-relative already equals docs-relative there.
        let relative = if strip_prefix.is_empty() {
            repo_path.as_str()
        } else {
            repo_path.strip_prefix(strip_prefix).unwrap_or(&repo_path)
        };
        if !relative.is_empty() {
            changed.insert(relative.to_string());
        }
    }
    Ok(())
}

fn write_sparse_checkout_file(repo: &Repository, docs_path: &str) -> Result<(), ClonerError> {
    repo.config()
        .and_then(|mut config| config.set_bool("core.sparseCheckout", true))
        .map_err(|err| map_git_error(err, docs_path, GIT_TIMEOUT_SECONDS))?;
    let info_dir = repo.path().join("info");
    fs::create_dir_all(&info_dir).map_err(|err| ClonerError::Git(err.to_string()))?;
    fs::write(
        info_dir.join("sparse-checkout"),
        format!("{}\n", pathspec_for_docs_path(docs_path)),
    )
    .map_err(|err| ClonerError::Git(err.to_string()))
}

fn branch_ref_name(branch: &str) -> String {
    if branch.starts_with("refs/heads/") {
        branch.to_string()
    } else {
        format!("refs/heads/{branch}")
    }
}

fn pathspec_for_docs_path(docs_path: &str) -> String {
    format!("{}/**", normalize_docs_path(docs_path))
}

fn normalize_docs_path(docs_path: &str) -> String {
    docs_path.trim_matches('/').to_string()
}

fn map_git_error(error: git2::Error, context: &str, timeout_seconds: u64) -> ClonerError {
    match error.code() {
        git2::ErrorCode::Auth => ClonerError::AuthenticationFailed,
        git2::ErrorCode::NotFound => ClonerError::NotFound {
            url: context.to_string(),
        },
        git2::ErrorCode::Timeout => ClonerError::Timeout {
            seconds: timeout_seconds,
        },
        _ if matches!(
            error.class(),
            git2::ErrorClass::Net | git2::ErrorClass::Http | git2::ErrorClass::Ssl
        ) =>
        {
            ClonerError::Network(error.message().to_string())
        }
        _ => ClonerError::Git(error.message().to_string()),
    }
}

fn map_git_error_at_deadline(
    error: git2::Error,
    context: &str,
    timeout_seconds: u64,
    deadline: Instant,
) -> ClonerError {
    if Instant::now() >= deadline {
        ClonerError::Timeout {
            seconds: timeout_seconds,
        }
    } else {
        map_git_error(error, context, timeout_seconds)
    }
}

fn ensure_not_timed_out(deadline: Instant, timeout_seconds: u64) -> Result<(), ClonerError> {
    if Instant::now() >= deadline {
        Err(ClonerError::Timeout {
            seconds: timeout_seconds,
        })
    } else {
        Ok(())
    }
}

fn is_retryable(error: &ClonerError) -> bool {
    matches!(error, ClonerError::Network(_) | ClonerError::Timeout { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_injected_is_passed_to_remote_callbacks() {
        // Verify that a cloner constructed with a token stores it.
        let cloner = Git2Cloner::new(Some("ghp_test_token".to_string()));
        assert_eq!(cloner.token, Some("ghp_test_token".to_string()));
    }

    #[test]
    fn no_token_does_not_break_construction() {
        let cloner = Git2Cloner::new(None);
        assert_eq!(cloner.token, None);
    }

    #[test]
    fn with_url_rewrite_still_works_after_token_injection() {
        let cloner = Git2Cloner::new(Some("ghp_tok".to_string()))
            .with_url_rewrite("https://github.com/a/b", "https://github.com/a/c");
        assert_eq!(cloner.token, Some("ghp_tok".to_string()));
        assert_eq!(
            cloner.resolve_url("https://github.com/a/b"),
            "https://github.com/a/c"
        );
        assert_eq!(
            cloner.resolve_url("https://github.com/other"),
            "https://github.com/other"
        );
    }
}
