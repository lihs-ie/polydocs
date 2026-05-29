use crate::Preset;

#[cfg_attr(feature = "mock", mockall::automock)]
#[allow(clippy::needless_lifetimes)]
pub trait PresetRegistry: Send + Sync {
    fn get<'a>(&'a self, name: &str) -> Option<&'a Preset>;

    fn all<'a>(&'a self) -> Vec<&'a Preset>;

    fn is_trusted_origin(&self, url: &str) -> bool;
}

#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("preset not found: {name}")]
    NotFound { name: String },
    #[error("validation failed: {field} — {reason}")]
    ValidationFailed { field: String, reason: String },
    #[error("yaml parse error: {0}")]
    YamlParse(String),
}
