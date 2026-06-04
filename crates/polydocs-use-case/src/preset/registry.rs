use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use include_dir::{Dir, include_dir};
use polydocs_domain::{
    BaseUrl, DocsPath, LibraryName, Preset, PresetError, PresetIdentifier, PresetRegistry,
};

use super::schema::PresetSchema;

/// The workspace `presets/` directory embedded into the binary at compile time.
///
/// Bundling the YAML files means `polydocs` ships with a curated preset set
/// without requiring an XDG data directory to be populated at install time.
static BUNDLED_PRESETS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../presets");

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

    /// Builds the registry from the preset YAML files embedded in the binary.
    ///
    /// Iterates the `presets/` directory captured at compile time, parses every
    /// `*.yaml` file, and inserts the resulting `Preset` keyed by identifier.
    /// Unlike [`load`](Self::load) this never touches the filesystem, so it is
    /// the default registry source when no user presets directory is present.
    pub fn bundled() -> Result<Self, PresetError> {
        let mut presets = HashMap::new();

        for file in BUNDLED_PRESETS.files() {
            let path = file.path();
            if path.extension().and_then(|os_str| os_str.to_str()) != Some("yaml") {
                continue;
            }

            let source = path.display().to_string();
            let raw = file.contents_utf8().ok_or_else(|| {
                PresetError::YamlParse(format!("bundled preset {source} is not valid UTF-8"))
            })?;

            let preset = parse_preset_yaml(raw, &source)?;
            presets.insert(preset.identifier.as_str().to_string(), preset);
        }

        Ok(Self { presets })
    }

    fn load_single_file(path: &PathBuf) -> Result<Preset, PresetError> {
        let raw = std::fs::read_to_string(path).map_err(|error| {
            PresetError::YamlParse(format!("cannot read {}: {error}", path.display()))
        })?;

        parse_preset_yaml(&raw, &path.display().to_string())
    }
}

/// Parses a single preset YAML document into a `Preset` domain entity.
///
/// `source` is used only for error messages (a file path or a bundled label).
fn parse_preset_yaml(raw: &str, source: &str) -> Result<Preset, PresetError> {
    let schema: PresetSchema = serde_yaml_ng::from_str(raw)
        .map_err(|error| PresetError::YamlParse(format!("cannot parse {source}: {error}")))?;

    build_preset(schema)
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
        schema.description,
        schema.keywords,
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

    fn nearest<'a>(&'a self, name: &str, n: usize) -> Vec<&'a str> {
        nearest_keys(self.presets.keys().map(String::as_str), name, n)
    }
}

/// Threshold above which a Jaro-Winkler similarity score counts as a
/// "did you mean" candidate. `nextjs` vs `next.js` scores ~0.94; unrelated
/// names like `python` vs the curated presets score below this.
const NEAREST_SIMILARITY_THRESHOLD: f64 = 0.8;

/// Ranks `candidates` by Jaro-Winkler similarity to `query`, keeps only those
/// at or above [`NEAREST_SIMILARITY_THRESHOLD`], and returns the top `n` keys
/// best-match first.
///
/// Ties on score are broken by the candidate name (ascending) so the output is
/// deterministic regardless of `HashMap` iteration order.
fn nearest_keys<'a>(
    candidates: impl Iterator<Item = &'a str>,
    query: &str,
    n: usize,
) -> Vec<&'a str> {
    // Preset keys are lowercase while callers query in natural case (e.g.
    // "NextJS"). Case-fold both sides so similarity reflects spelling, not casing.
    let query = query.to_lowercase();
    let mut scored: Vec<(f64, &'a str)> = candidates
        .map(|candidate| {
            (
                strsim::jaro_winkler(&query, &candidate.to_lowercase()),
                candidate,
            )
        })
        .filter(|(score, _)| *score >= NEAREST_SIMILARITY_THRESHOLD)
        .collect();

    scored.sort_by(|(left_score, left_name), (right_score, right_name)| {
        right_score
            .partial_cmp(left_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left_name.cmp(right_name))
    });

    scored
        .into_iter()
        .take(n)
        .map(|(_, candidate)| candidate)
        .collect()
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

    // -------------------------------------------------------------------------
    // Bundled-registry tests
    // -------------------------------------------------------------------------

    #[test]
    fn load_parses_description_and_keywords() {
        let directory = TempDir::new().unwrap();
        write_yaml(
            &directory,
            "fastapi.yaml",
            r#"
identifier: fastapi
name: FastAPI
repo: "https://github.com/fastapi/fastapi"
branch: master
docs_path: "docs/en/docs"
base_url: "https://fastapi.tiangolo.com/"
extensions: ["md"]
description: "Modern Python web framework."
keywords:
  - python
  - web framework
"#,
        );

        let registry = YamlPresetRegistry::load(directory.path()).unwrap();
        let preset = registry.get("fastapi").expect("fastapi preset present");
        assert_eq!(
            preset.description.as_deref(),
            Some("Modern Python web framework.")
        );
        assert_eq!(
            preset.keywords,
            vec!["python".to_string(), "web framework".to_string()]
        );
    }

    #[test]
    fn bundled_loads_all_curated_presets() {
        let registry = YamlPresetRegistry::bundled().expect("bundled presets must parse");

        assert!(
            registry.all().len() >= 33,
            "expected at least 33 bundled presets, got: {}",
            registry.all().len()
        );

        let fastapi = registry
            .get("fastapi")
            .expect("bundled registry must contain the fastapi preset");
        let description = fastapi
            .description
            .as_deref()
            .expect("fastapi preset must carry a description");
        assert!(
            !description.trim().is_empty(),
            "fastapi description must be non-empty"
        );
        assert!(
            !fastapi.keywords.is_empty(),
            "fastapi preset must carry keywords"
        );
    }

    // -------------------------------------------------------------------------
    // Fuzzy "did you mean" tests (PresetRegistry::nearest)
    // -------------------------------------------------------------------------

    /// Builds a registry containing only a `nextjs` preset for nearest() tests.
    ///
    /// Preset identifiers are validated against `^[a-z][a-z0-9-]*$`, so the
    /// canonical key is `nextjs` (the `next.js` spelling lives in the display
    /// name, not the identifier). Fuzzy matching is therefore exercised with a
    /// typo'd query rather than a punctuation variant.
    fn nextjs_only_registry() -> YamlPresetRegistry {
        let directory = TempDir::new().unwrap();
        write_yaml(
            &directory,
            "nextjs.yaml",
            r#"
identifier: "nextjs"
name: "Next.js"
repo: "https://github.com/vercel/next.js"
branch: "canary"
docs_path: "docs"
base_url: "https://nextjs.org/docs"
extensions: ["md", "mdx"]
"#,
        );
        YamlPresetRegistry::load(directory.path()).unwrap()
    }

    #[test]
    fn nearest_suggests_close_match_above_threshold() {
        let registry = nextjs_only_registry();

        // `nextjss` (typo) vs `nextjs` scores ~0.98 (>= 0.8 threshold).
        let suggestions = registry.nearest("nextjss", 3);
        assert_eq!(
            suggestions,
            vec!["nextjs"],
            "nearest('nextjss') must suggest 'nextjs'"
        );
    }

    #[test]
    fn nearest_suggests_nothing_for_unrelated_query() {
        let registry = nextjs_only_registry();

        // `python` vs `nextjs` scores well below 0.8.
        let suggestions = registry.nearest("python", 3);
        assert!(
            suggestions.is_empty(),
            "nearest('python') must suggest nothing, got: {suggestions:?}"
        );
    }

    #[test]
    fn nearest_caps_results_at_n_and_orders_best_first() {
        let directory = TempDir::new().unwrap();
        for identifier in ["react", "reactjs", "preact", "react-native"] {
            write_yaml(
                &directory,
                &format!("{identifier}.yaml"),
                &format!(
                    r#"
identifier: "{identifier}"
name: "{identifier}"
repo: "https://github.com/example/{identifier}"
branch: "main"
docs_path: "docs"
base_url: "https://example.com/{identifier}"
"#
                ),
            );
        }
        let registry = YamlPresetRegistry::load(directory.path()).unwrap();

        let suggestions = registry.nearest("react", 2);
        assert_eq!(suggestions.len(), 2, "must cap at n=2");
        assert_eq!(
            suggestions[0], "react",
            "exact match must rank first (score 1.0)"
        );
    }

    #[test]
    fn bundled_registry_suggests_for_common_typo() {
        // End-to-end-ish: the bundled curated set ships a `nextjs` preset, so a
        // near-miss typo like `nextjss` (>= 0.8 Jaro-Winkler) must surface it.
        let registry = YamlPresetRegistry::bundled().expect("bundled presets must parse");
        let suggestions = registry.nearest("nextjss", 3);
        assert!(
            suggestions.contains(&"nextjs"),
            "bundled nearest('nextjss') must include 'nextjs', got: {suggestions:?}"
        );
    }

    #[test]
    fn nearest_matching_is_case_insensitive() {
        // Preset identifiers are lowercase, but agents query in natural case.
        // Both a mixed-case and an all-caps query must surface the lowercase key.
        let registry = nextjs_only_registry();
        for query in ["NextJS", "NEXTJS"] {
            let suggestions = registry.nearest(query, 3);
            assert_eq!(
                suggestions,
                vec!["nextjs"],
                "nearest('{query}') must suggest 'nextjs'"
            );
        }
    }
}
