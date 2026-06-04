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
            staleness_thresholds: StalenessThresholds::default(),
            description: None,
            keywords: Vec::new(),
        }
    }

    pub fn update_synced_sha(&mut self, sha: CommitSha, synced_at: DateTime<Utc>) {
        self.last_synced_sha = Some(sha);
        self.last_synced_at = Some(synced_at);
    }
}
