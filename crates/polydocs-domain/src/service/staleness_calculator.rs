use chrono::{DateTime, Utc};

use crate::{CommitSha, Document, StalenessBand, StalenessThresholds};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StalenessInfo {
    pub age_days: u64,
    pub staleness_band: StalenessBand,
    pub is_latest: bool,
    pub commits_behind: u64,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StalenessCalculator;

impl StalenessCalculator {
    pub fn calculate(
        document: &Document,
        now: DateTime<Utc>,
        thresholds: &StalenessThresholds,
        library_last_synced_sha: Option<&CommitSha>,
        origin_head_sha: Option<&CommitSha>,
        commits_behind_count: u64,
    ) -> StalenessInfo {
        let age_days = (now - document.last_updated).num_days().max(0) as u64;
        let staleness_band = Self::band(age_days, thresholds);
        let is_latest = library_last_synced_sha
            .zip(origin_head_sha)
            .is_some_and(|(synced, head)| synced == head);

        StalenessInfo {
            age_days,
            staleness_band,
            is_latest,
            commits_behind: if is_latest { 0 } else { commits_behind_count },
        }
    }

    fn band(age_days: u64, thresholds: &StalenessThresholds) -> StalenessBand {
        if age_days < thresholds.fresh_days as u64 {
            StalenessBand::Fresh
        } else if age_days < thresholds.recent_days as u64 {
            StalenessBand::Recent
        } else if age_days <= thresholds.stale_days as u64 {
            StalenessBand::Stale
        } else {
            StalenessBand::Outdated
        }
    }
}
