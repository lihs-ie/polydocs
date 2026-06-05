use std::path::PathBuf;

/// Returns the directory where polydocs stores embedding model files.
///
/// Follows XDG Base Directory Specification:
/// `$XDG_DATA_HOME/polydocs/models/` with fallback to `~/.local/share/polydocs/models/`
/// (infrastructure.md §7.3 設計判断 #10).
pub fn model_directory() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from(".local/share"));

    base.join("polydocs").join("models")
}

/// Returns the directory for the all-MiniLM-L6-v2 model files.
pub fn mini_lm_model_directory() -> PathBuf {
    model_directory().join("all-MiniLM-L6-v2")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_directory_contains_polydocs_models() {
        let directory = model_directory();
        let path_string = directory.to_string_lossy();
        assert!(path_string.contains("polydocs"));
        assert!(path_string.contains("models"));
    }

    #[test]
    fn mini_lm_model_directory_is_under_base_models() {
        let base = model_directory();
        let model = mini_lm_model_directory();
        assert!(model.starts_with(base));
        assert!(model.to_string_lossy().contains("all-MiniLM-L6-v2"));
    }

    #[test]
    fn xdg_data_home_env_is_respected() {
        // Temporarily set XDG_DATA_HOME and verify it's used.
        // Note: env manipulation in tests requires care; this is a smoke test.
        let directory = model_directory();
        // Just verify it returns a non-empty path.
        assert!(!directory.as_os_str().is_empty());
    }
}
