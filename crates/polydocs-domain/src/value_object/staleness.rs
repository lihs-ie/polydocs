use serde::{Deserialize, Serialize};

use super::ValidationError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StalenessBand {
    Fresh,
    Recent,
    Stale,
    Outdated,
}

impl StalenessBand {
    pub fn is_warning(self) -> bool {
        matches!(self, Self::Stale | Self::Outdated)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StalenessThresholds {
    pub fresh_days: u32,
    pub recent_days: u32,
    pub stale_days: u32,
}

impl StalenessThresholds {
    pub fn new(
        fresh_days: u32,
        recent_days: u32,
        stale_days: u32,
    ) -> Result<Self, ValidationError> {
        if fresh_days == 0 || recent_days <= fresh_days || stale_days <= recent_days {
            return Err(ValidationError::OutOfRange {
                field: "StalenessThresholds".into(),
            });
        }
        Ok(Self {
            fresh_days,
            recent_days,
            stale_days,
        })
    }

    pub fn default_thresholds() -> Self {
        Self {
            fresh_days: 30,
            recent_days: 180,
            stale_days: 365,
        }
    }
}

impl Default for StalenessThresholds {
    fn default() -> Self {
        Self::default_thresholds()
    }
}
