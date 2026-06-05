use chrono::{DateTime, Utc};

use crate::{BaseUrl, CommitSha, DocsPath, LibraryIdentifier, LibraryName, StalenessThresholds};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub identifier: LibraryIdentifier,
    pub name: LibraryName,
    pub repo: BaseUrl,
    pub branch: String,
    pub docs_path: DocsPath,
    pub base_url: BaseUrl,
    pub last_synced_sha: Option<CommitSha>,
    pub last_synced_at: Option<DateTime<Utc>>,
    /// Origin HEAD SHA observed at the last remote freshness check (`polydocs
    /// outdated`) or sync. `None` until the library has been synced or checked.
    /// `is_latest` is derived by comparing this to `last_synced_sha`, so the
    /// read paths can surface honest freshness without any network access.
    pub origin_head_sha: Option<CommitSha>,
    /// Number of commits the indexed `last_synced_sha` is behind
    /// `origin_head_sha` (path-filtered to `docs_path`). `0` when up to date or
    /// not yet checked against the remote.
    pub commits_behind: u64,
    /// When the remote was last checked (`polydocs outdated`) or synced. `None`
    /// until the first sync/check.
    pub checked_at: Option<DateTime<Utc>>,
    pub staleness_thresholds: StalenessThresholds,
    /// One-line human-readable summary of the library, used by agents to
    /// disambiguate between libraries. Populated from the preset when the
    /// library is added; `None` when no preset description was supplied.
    pub description: Option<String>,
    /// Free-form search keywords aiding library discovery, surfaced to agents
    /// alongside `description`. Populated from the preset; order is preserved.
    pub keywords: Vec<String>,
}

impl Library {
    pub fn new(
        identifier: LibraryIdentifier,
        name: LibraryName,
        repo: BaseUrl,
        branch: String,
        docs_path: DocsPath,
        base_url: BaseUrl,
    ) -> Self {
        Self {
            identifier,
            name,
            repo,
            branch,
            docs_path,
            base_url,
            last_synced_sha: None,
            last_synced_at: None,
            origin_head_sha: None,
            commits_behind: 0,
            checked_at: None,
            staleness_thresholds: StalenessThresholds::default(),
            description: None,
            keywords: Vec::new(),
        }
    }

    /// Records a successful sync to `sha`.
    ///
    /// A sync means that, as of `synced_at`, the index is at the remote HEAD
    /// `sha` with zero commits behind, so this also resets the remote-freshness
    /// fields (`origin_head_sha`, `commits_behind`, `checked_at`). `is_latest`
    /// therefore reads `true` until a later `polydocs outdated` check observes
    /// the remote advancing.
    pub fn update_synced_sha(&mut self, sha: CommitSha, synced_at: DateTime<Utc>) {
        self.last_synced_sha = Some(sha.clone());
        self.last_synced_at = Some(synced_at);
        self.origin_head_sha = Some(sha);
        self.commits_behind = 0;
        self.checked_at = Some(synced_at);
    }

    /// Records the result of a remote freshness check (`polydocs outdated`)
    /// without changing `last_synced_sha` — no re-indexing occurred. Only
    /// `origin_head_sha`, `commits_behind`, and `checked_at` are updated.
    pub fn mark_freshness_checked(
        &mut self,
        origin_head_sha: CommitSha,
        commits_behind: u64,
        checked_at: DateTime<Utc>,
    ) {
        self.origin_head_sha = Some(origin_head_sha);
        self.commits_behind = commits_behind;
        self.checked_at = Some(checked_at);
    }
}
