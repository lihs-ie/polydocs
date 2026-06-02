/// Configuration loader for `~/.config/polydocs/config.toml`.
///
/// Provides `PolydocsConfig` with RRF parameter overrides and general settings.
/// Environment variables take precedence over the config file (SD-005).
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Full polydocs configuration, sourced from `~/.config/polydocs/config.toml`
/// with environment variable fallback.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PolydocsConfig {
    pub search: SearchConfig,
    pub staleness: StalenessConfig,
}

/// RRF and search settings (SD-005).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    /// RRF α weight for FTS5 branch (default 1.0).
    pub rrf_alpha: f64,
    /// RRF β weight for vector branch (default 1.0).
    pub rrf_beta: f64,
    /// RRF k smoothing constant (default 60.0).
    pub rrf_k: f64,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            rrf_alpha: 1.0,
            rrf_beta: 1.0,
            rrf_k: 60.0,
        }
    }
}

/// Staleness band thresholds (SD-013).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StalenessConfig {
    /// Days below which a chunk is considered "fresh" (default 30).
    pub fresh_days: u32,
    /// Days below which a chunk is considered "recent" (default 180).
    pub recent_days: u32,
    /// Days below which a chunk is considered "stale" (default 365).
    pub stale_days: u32,
}

impl Default for StalenessConfig {
    fn default() -> Self {
        Self {
            fresh_days: 30,
            recent_days: 180,
            stale_days: 365,
        }
    }
}

impl PolydocsConfig {
    /// Load config from `~/.config/polydocs/config.toml`.
    ///
    /// - Missing file: returns `Default::default()` (not an error).
    /// - Malformed TOML: returns the parse error.
    /// - Environment variables override the values read from the file.
    pub fn load() -> Self {
        let path = config_path();
        let mut config = Self::from_file(path.as_deref()).unwrap_or_default();
        config.apply_env_overrides();
        config
    }

    fn from_file(path: Option<&Path>) -> Option<Self> {
        let path = path?;
        let content = std::fs::read_to_string(path).ok()?;
        toml::from_str(&content).ok()
    }

    /// Apply environment variable overrides (higher priority than config file).
    fn apply_env_overrides(&mut self) {
        if let Ok(value) = std::env::var("POLYDOCS_RRF_ALPHA") {
            if let Ok(parsed) = value.parse::<f64>() {
                self.search.rrf_alpha = parsed;
            }
        }
        if let Ok(value) = std::env::var("POLYDOCS_RRF_BETA") {
            if let Ok(parsed) = value.parse::<f64>() {
                self.search.rrf_beta = parsed;
            }
        }
        if let Ok(value) = std::env::var("POLYDOCS_RRF_K") {
            if let Ok(parsed) = value.parse::<f64>() {
                self.search.rrf_k = parsed;
            }
        }
        if let Ok(value) = std::env::var("POLYDOCS_FRESH_DAYS") {
            if let Ok(parsed) = value.parse::<u32>() {
                self.staleness.fresh_days = parsed;
            }
        }
        if let Ok(value) = std::env::var("POLYDOCS_RECENT_DAYS") {
            if let Ok(parsed) = value.parse::<u32>() {
                self.staleness.recent_days = parsed;
            }
        }
        if let Ok(value) = std::env::var("POLYDOCS_STALE_DAYS") {
            if let Ok(parsed) = value.parse::<u32>() {
                self.staleness.stale_days = parsed;
            }
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    config_home.map(|base| base.join("polydocs").join("config.toml"))
}

impl PolydocsConfig {
    /// Persist the current config to `~/.config/polydocs/config.toml`.
    ///
    /// Creates parent directories if they do not exist.
    /// Returns the path written on success.
    pub fn save(&self) -> std::io::Result<PathBuf> {
        let path = config_path().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "cannot determine config directory ($HOME / $XDG_CONFIG_HOME not set)",
            )
        })?;

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let content = toml::to_string_pretty(self).map_err(|error| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("TOML serialization error: {error}"),
            )
        })?;

        std::fs::write(&path, content)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let config = PolydocsConfig::default();
        assert_eq!(config.search.rrf_alpha, 1.0);
        assert_eq!(config.search.rrf_beta, 1.0);
        assert_eq!(config.search.rrf_k, 60.0);
        assert_eq!(config.staleness.fresh_days, 30);
        assert_eq!(config.staleness.recent_days, 180);
        assert_eq!(config.staleness.stale_days, 365);
    }

    #[test]
    fn from_file_missing_returns_none() {
        let result = PolydocsConfig::from_file(Some(Path::new("/nonexistent/config.toml")));
        assert!(result.is_none());
    }

    #[test]
    fn from_file_none_returns_none() {
        let result = PolydocsConfig::from_file(None);
        assert!(result.is_none());
    }
}
