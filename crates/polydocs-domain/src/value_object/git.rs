use serde::{Deserialize, Serialize};

use super::ValidationError;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CommitSha(String);

impl CommitSha {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if !(7..=64).contains(&value.len()) || !value.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(ValidationError::InvalidFormat {
                field: "CommitSha".into(),
                reason: "must be 7-64 hex chars".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
