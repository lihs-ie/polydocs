use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::{CommitSha, DocsPath, LibraryIdentifier};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameEntry {
    pub library: LibraryIdentifier,
    pub file_path: DocsPath,
    pub commit_sha: CommitSha,
    pub blame_lines: HashMap<u32, BlameLineInfo>,
    pub cached_at: DateTime<Utc>,
}

impl BlameEntry {
    pub fn new(
        library: LibraryIdentifier,
        file_path: DocsPath,
        commit_sha: CommitSha,
        blame_lines: HashMap<u32, BlameLineInfo>,
        cached_at: DateTime<Utc>,
    ) -> Self {
        Self {
            library,
            file_path,
            commit_sha,
            blame_lines,
            cached_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLineInfo {
    pub sha: CommitSha,
    pub author_time: DateTime<Utc>,
}

impl BlameLineInfo {
    pub fn new(sha: CommitSha, author_time: DateTime<Utc>) -> Self {
        Self { sha, author_time }
    }
}
