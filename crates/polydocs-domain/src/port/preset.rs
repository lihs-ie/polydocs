use crate::Preset;

#[cfg_attr(feature = "mock", mockall::automock)]
#[allow(clippy::needless_lifetimes)]
pub trait PresetRegistry: Send + Sync {
    fn get<'a>(&'a self, name: &str) -> Option<&'a Preset>;

    fn all<'a>(&'a self) -> Vec<&'a Preset>;

    fn is_trusted_origin(&self, url: &str) -> bool;

    /// Returns up to `n` preset identifiers whose names are the closest
    /// fuzzy matches for `name`, ordered best-match first.
    ///
    /// Used to power "did you mean: X, Y, Z?" suggestions when a lookup by
    /// exact identifier fails. The similarity metric and threshold live in the
    /// implementation (use-case layer); the domain only owns the contract.
    fn nearest<'a>(&'a self, name: &str, n: usize) -> Vec<&'a str>;
}

#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("preset not found: {name}")]
    NotFound {
        name: String,
        /// Closest fuzzy-matched preset identifiers, ordered best-match first.
        /// Empty when no preset is similar enough to suggest.
        suggestions: Vec<String>,
    },
    #[error("validation failed: {field} — {reason}")]
    ValidationFailed { field: String, reason: String },
    #[error("yaml parse error: {0}")]
    YamlParse(String),
}
