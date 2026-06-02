use serde::{Deserialize, Serialize};

/// Raw YAML representation of a single preset file.
///
/// Each `presets/<library-name>.yaml` file maps to this struct.
/// Fields are `Option<String>` so that `serde_yaml_ng` can deserialise
/// even when required fields are absent; explicit presence checks then
/// produce `PresetError::ValidationFailed` with a clear field name instead
/// of an opaque parse error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetSchema {
    /// Identifier used in CLI commands (e.g. `polydocs add nextjs`).
    pub identifier: Option<String>,

    /// Human-readable library name (e.g. "Next.js").
    pub name: Option<String>,

    /// GitHub repository URL (must start with https://).
    pub repo: Option<String>,

    /// Branch to check out (e.g. "main", "canary").
    pub branch: Option<String>,

    /// Relative path inside the repository that contains the docs.
    pub docs_path: Option<String>,

    /// Public base URL for the documentation website.
    pub base_url: Option<String>,

    /// File extensions to include when walking the docs directory.
    /// Defaults to `["md", "mdx"]` when omitted.
    #[serde(default = "default_extensions")]
    pub extensions: Vec<String>,
}

fn default_extensions() -> Vec<String> {
    vec!["md".to_string(), "mdx".to_string()]
}
