use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use polydocs_domain::{
    BaseUrl, DocsPath, LibraryName, Preset, PresetError, PresetIdentifier, PresetRegistry,
};

use super::schema::PresetSchema;

/// Loads preset definitions from a directory of YAML files and provides
/// the `PresetRegistry` interface to use-case and presentation layers.
///
/// Each file in `presets_dir` named `<library-name>.yaml` is parsed into
/// a `PresetSchema`, validated (required fields, value-object constraints),
/// and stored as a `Preset` domain entity.
///
/// # Errors
///
/// Returns `PresetError::ValidationFailed` when a required field is missing
/// or a value-object constraint is violated. Returns `PresetError::YamlParse`
/// when the YAML itself is malformed.
#[derive(Debug)]
pub struct YamlPresetRegistry {
    presets: HashMap<String, Preset>,
}

impl YamlPresetRegistry {
    /// Returns an empty registry with no presets registered.
    ///
    /// Useful as a fallback when no presets directory is available.
    pub fn empty() -> Self {
        Self {
            presets: HashMap::new(),
        }
    }

    /// Reads every `*.yaml` file in `presets_dir` and builds the registry.
    pub fn load(presets_dir: &Path) -> Result<Self, PresetError> {
        let mut presets = HashMap::new();

        let entries = std::fs::read_dir(presets_dir).map_err(|error| {
            PresetError::YamlParse(format!(
                "cannot open presets directory {}: {error}",
                presets_dir.display()
            ))
        })?;

        for entry in entries {
            let entry = entry.map_err(|error| {
                PresetError::YamlParse(format!("cannot read directory entry: {error}"))
            })?;

            let path = entry.path();
            if path.extension().and_then(|os_str| os_str.to_str()) != Some("yaml") {
                continue;
            }

            let preset = Self::load_single_file(&path)?;
            presets.insert(preset.identifier.as_str().to_string(), preset);
        }

        Ok(Self { presets })
    }

    fn load_single_file(path: &PathBuf) -> Result<Preset, PresetError> {
        let raw = std::fs::read_to_string(path).map_err(|error| {
            PresetError::YamlParse(format!("cannot read {}: {error}", path.display()))
        })?;

        let schema: PresetSchema = serde_yaml_ng::from_str(&raw).map_err(|error| {
            PresetError::YamlParse(format!("cannot parse {}: {error}", path.display()))
        })?;

        build_preset(schema)
    }
}

/// Converts a `PresetSchema` into a `Preset` domain entity,
/// checking required fields and applying domain value-object constructors.
fn build_preset(schema: PresetSchema) -> Result<Preset, PresetError> {
    let raw_identifier = require_field("identifier", schema.identifier)?;
    let raw_repo = require_field("repo", schema.repo)?;
    let raw_branch = require_field("branch", schema.branch)?;
    let raw_docs_path = require_field("docs_path", schema.docs_path)?;
    let raw_base_url = require_field("base_url", schema.base_url)?;
    let raw_name = require_field("name", schema.name)?;

    let identifier =
        PresetIdentifier::new(&raw_identifier).map_err(|error| PresetError::ValidationFailed {
            field: "identifier".to_string(),
            reason: error.to_string(),
        })?;

    let name = LibraryName::new(&raw_name).map_err(|error| PresetError::ValidationFailed {
        field: "name".to_string(),
        reason: error.to_string(),
    })?;

    let repo = BaseUrl::new(&raw_repo).map_err(|error| PresetError::ValidationFailed {
        field: "repo".to_string(),
        reason: error.to_string(),
    })?;

    let docs_path =
        DocsPath::new(&raw_docs_path).map_err(|error| PresetError::ValidationFailed {
            field: "docs_path".to_string(),
            reason: error.to_string(),
        })?;

    let base_url = BaseUrl::new(&raw_base_url).map_err(|error| PresetError::ValidationFailed {
        field: "base_url".to_string(),
        reason: error.to_string(),
    })?;

    Ok(Preset::new(
        identifier,
        name,
        repo,
        raw_branch,
        docs_path,
        base_url,
        schema.extensions,
    ))
}

/// Returns `PresetError::ValidationFailed` when an optional field is `None`.
fn require_field(field: &'static str, value: Option<String>) -> Result<String, PresetError> {
    value.ok_or_else(|| PresetError::ValidationFailed {
        field: field.to_string(),
        reason: format!("{field} is required"),
    })
}

impl PresetRegistry for YamlPresetRegistry {
    fn get<'a>(&'a self, name: &str) -> Option<&'a Preset> {
        self.presets.get(name)
    }

    fn all(&self) -> Vec<&Preset> {
        self.presets.values().collect()
    }

    fn is_trusted_origin(&self, url: &str) -> bool {
        let Some(origin) = extract_origin(url) else {
            return false;
        };
        self.presets.values().any(|preset| {
            extract_origin(preset.repo.as_str())
                .map(|repo_origin| repo_origin == origin)
                .unwrap_or(false)
        })
    }
}

/// Extracts the scheme + authority (origin) from a URL string.
///
/// Returns `None` when the URL cannot be parsed or has no host.
fn extract_origin(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let scheme = parsed.scheme();
    let port_suffix = parsed
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    Some(format!("{scheme}://{host}{port_suffix}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn write_yaml(directory: &TempDir, filename: &str, content: &str) {
        fs::write(directory.path().join(filename), content).expect("write test YAML");
    }

    fn valid_nextjs_yaml() -> &'static str {
        r#"
identifier: nextjs
name: "Next.js"
repo: "https://github.com/vercel/next.js"
branch: "canary"
docs_path: "docs"
base_url: "https://nextjs.org/docs"
extensions: ["md", "mdx"]
"#
    }

    // -------------------------------------------------------------------------
    // Happy-path tests
    // -------------------------------------------------------------------------

    #[test]
    fn load_returns_preset_for_valid_yaml() {
        let directory = TempDir::new().unwrap();
        write_yaml(&directory, "nextjs.yaml", valid_nextjs_yaml());

        let registry = YamlPresetRegistry::load(directory.path()).unwrap();

        let preset = registry
            .get("nextjs")
            .expect("nextjs preset must be present");
        assert_eq!(preset.identifier.as_str(), "nextjs");
        assert_eq!(preset.branch, "canary");
        assert_eq!(preset.docs_path.as_str(), "docs");
    }

    #[test]
    fn all_returns_all_loaded_presets() {
        let directory = TempDir::new().unwrap();
        write_yaml(&directory, "nextjs.yaml", valid_nextjs_yaml());
        write_yaml(
            &directory,
            "react.yaml",
            r#"
identifier: react
name: "React"
repo: "https://github.com/reactjs/react.dev"
branch: "main"
docs_path: "src/content"
base_url: "https://react.dev"
"#,
        );

        let registry = YamlPresetRegistry::load(directory.path()).unwrap();
        assert_eq!(registry.all().len(), 2);
    }

    #[test]
    fn is_trusted_origin_returns_true_for_registered_repo_origin() {
        let directory = TempDir::new().unwrap();
        write_yaml(&directory, "nextjs.yaml", valid_nextjs_yaml());

        let registry = YamlPresetRegistry::load(directory.path()).unwrap();

        assert!(registry.is_trusted_origin("https://github.com/vercel/next.js"));
        // same origin, different path
        assert!(registry.is_trusted_origin("https://github.com/vercel/another-repo"));
    }

    #[test]
    fn is_trusted_origin_returns_false_for_unknown_origin() {
        let directory = TempDir::new().unwrap();
        write_yaml(&directory, "nextjs.yaml", valid_nextjs_yaml());

        let registry = YamlPresetRegistry::load(directory.path()).unwrap();

        assert!(!registry.is_trusted_origin("https://gitlab.com/some/project"));
    }

    #[test]
    fn non_yaml_files_are_ignored() {
        let directory = TempDir::new().unwrap();
        write_yaml(&directory, "nextjs.yaml", valid_nextjs_yaml());
        fs::write(directory.path().join("README.md"), "# readme").unwrap();
        fs::write(directory.path().join(".gitkeep"), "").unwrap();

        let registry = YamlPresetRegistry::load(directory.path()).unwrap();
        assert_eq!(registry.all().len(), 1);
    }

    // -------------------------------------------------------------------------
    // Validation-failure tests
    // -------------------------------------------------------------------------

    #[test]
    fn missing_repo_field_returns_validation_failed() {
        let directory = TempDir::new().unwrap();
        write_yaml(
            &directory,
            "bad.yaml",
            r#"
identifier: bad-preset
name: "Bad"
branch: "main"
docs_path: "docs"
base_url: "https://example.com"
"#,
        );

        let error = YamlPresetRegistry::load(directory.path()).unwrap_err();
        assert!(
            matches!(error, PresetError::ValidationFailed { .. }),
            "expected ValidationFailed, got: {error:?}"
        );
    }

    #[test]
    fn missing_branch_field_returns_validation_failed() {
        let directory = TempDir::new().unwrap();
        write_yaml(
            &directory,
            "bad.yaml",
            r#"
identifier: bad-preset
name: "Bad"
repo: "https://github.com/some/repo"
docs_path: "docs"
base_url: "https://example.com"
"#,
        );

        let error = YamlPresetRegistry::load(directory.path()).unwrap_err();
        assert!(
            matches!(error, PresetError::ValidationFailed { .. }),
            "expected ValidationFailed, got: {error:?}"
        );
    }

    #[test]
    fn missing_docs_path_field_returns_validation_failed() {
        let directory = TempDir::new().unwrap();
        write_yaml(
            &directory,
            "bad.yaml",
            r#"
identifier: bad-preset
name: "Bad"
repo: "https://github.com/some/repo"
branch: "main"
base_url: "https://example.com"
"#,
        );

        let error = YamlPresetRegistry::load(directory.path()).unwrap_err();
        assert!(
            matches!(error, PresetError::ValidationFailed { .. }),
            "expected ValidationFailed, got: {error:?}"
        );
    }

    #[test]
    fn non_https_repo_url_returns_validation_failed() {
        let directory = TempDir::new().unwrap();
        write_yaml(
            &directory,
            "bad.yaml",
            r#"
identifier: bad-preset
name: "Bad"
repo: "http://github.com/some/repo"
branch: "main"
docs_path: "docs"
base_url: "https://example.com"
"#,
        );

        let error = YamlPresetRegistry::load(directory.path()).unwrap_err();
        assert!(
            matches!(error, PresetError::ValidationFailed { .. }),
            "expected ValidationFailed, got: {error:?}"
        );
    }

    #[test]
    fn malformed_yaml_returns_yaml_parse_error() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("bad.yaml"), "{ invalid: yaml: [}").unwrap();

        let error = YamlPresetRegistry::load(directory.path()).unwrap_err();
        assert!(
            matches!(error, PresetError::YamlParse(..)),
            "expected YamlParse, got: {error:?}"
        );
    }
}
