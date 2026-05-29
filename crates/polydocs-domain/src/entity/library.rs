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
        }
    }

    pub fn update_synced_sha(&mut self, sha: CommitSha, synced_at: DateTime<Utc>) {
        self.last_synced_sha = Some(sha);
        self.last_synced_at = Some(synced_at);
    }
}
