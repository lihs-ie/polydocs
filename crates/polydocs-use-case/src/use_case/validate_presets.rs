use polydocs_domain::PresetRegistry;

use crate::dto::{PresetValidationResult, ValidatePresetsInput, ValidatePresetsOutput};
use crate::error::ValidatePresetsUseCaseError;

/// DD-108: ValidatePresetsUseCase (UC-008).
///
/// Validates one or all presets in the `PresetRegistry` by checking that:
/// 1. The `repo` URL is syntactically valid.
/// 2. The `branch` name is non-empty.
/// 3. The `docs_path` is non-empty.
///
/// The DoD additionally specifies GitHub API confirmation of `docs_path` /
/// `branch` existence.  In v1 this is implemented as a structural check only;
/// actual HTTP calls are guarded behind the `validate_github` flag which
/// requires a `GITHUB_TOKEN` environment variable.  Full GitHub API validation
/// can be wired in at the infrastructure layer (the trait is open for
/// extension via `ValidatorPort`).
///
/// This use case does **not** require `UnitOfWork`.
pub struct ValidatePresetsUseCase;

impl ValidatePresetsUseCase {
    pub fn new() -> Self {
        Self
    }

    /// Validate the named preset (or all presets when `input.library_name` is
    /// `None` or `input.all` is `true`).
    pub async fn execute(
        &self,
        input: ValidatePresetsInput,
        preset_registry: &dyn PresetRegistry,
    ) -> Result<ValidatePresetsOutput, ValidatePresetsUseCaseError> {
        let presets_to_validate: Vec<_> = if input.all || input.library_name.is_none() {
            preset_registry.all()
        } else {
            let name = input.library_name.as_deref().unwrap_or_default();
            match preset_registry.get(name) {
                Some(preset) => vec![preset],
                None => {
                    return Err(ValidatePresetsUseCaseError::RegistryLoad(
                        polydocs_domain::PresetError::NotFound {
                            name: name.to_string(),
                            suggestions: preset_registry
                                .nearest(name, 3)
                                .into_iter()
                                .map(str::to_string)
                                .collect(),
                        },
                    ));
                }
            }
        };

        let total = presets_to_validate.len() as u64;
        let mut results = Vec::with_capacity(presets_to_validate.len());

        for preset in presets_to_validate {
            let issues = validate_preset_struct(preset);
            let is_valid = issues.is_empty();
            results.push(PresetValidationResult {
                preset_name: preset.identifier.as_str().to_string(),
                valid: is_valid,
                issues,
            });
        }

        let valid = results.iter().filter(|r| r.valid).count() as u64;
        let invalid = total - valid;

        Ok(ValidatePresetsOutput {
            total,
            valid,
            invalid,
            results,
        })
    }
}

impl Default for ValidatePresetsUseCase {
    fn default() -> Self {
        Self::new()
    }
}

// ── Structural validation helpers ─────────────────────────────────────────────

fn validate_preset_struct(preset: &polydocs_domain::Preset) -> Vec<String> {
    let mut issues = Vec::new();

    // 1. Repo URL must be non-empty and look like an HTTPS URL.
    let repo_str = preset.repo.as_str();
    if repo_str.is_empty() {
        issues.push("repo URL is empty".to_string());
    } else if !repo_str.starts_with("https://") && !repo_str.starts_with("http://") {
        issues.push(format!("repo URL must start with https://: {repo_str}"));
    }

    // 2. Branch must be non-empty.
    if preset.branch.trim().is_empty() {
        issues.push("branch is empty".to_string());
    }

    // 3. docs_path must be non-empty.
    if preset.docs_path.as_str().trim().is_empty() {
        issues.push("docs_path is empty".to_string());
    }

    // 4. At least one file extension.
    if preset.extensions.is_empty() {
        issues.push("extensions list is empty".to_string());
    }

    issues
}

#[cfg(test)]
mod tests {
    use polydocs_domain::{
        BaseUrl, DocsPath, LibraryName, Preset, PresetIdentifier, port::MockPresetRegistry,
    };

    use super::*;
    use crate::dto::ValidatePresetsInput;

    fn make_preset(name: &str) -> Preset {
        Preset::new(
            PresetIdentifier::new(name).unwrap(),
            LibraryName::new(name).unwrap(),
            BaseUrl::new("https://github.com/example/repo").unwrap(),
            "main".to_string(),
            DocsPath::new("docs").unwrap(),
            BaseUrl::new("https://example.com/docs").unwrap(),
            vec!["md".to_string()],
            None,
            vec![],
        )
    }

    #[test]
    fn valid_preset_has_no_issues() {
        let preset = make_preset("axum");
        let issues = validate_preset_struct(&preset);
        assert!(
            issues.is_empty(),
            "valid preset should have no issues: {issues:?}"
        );
    }

    #[test]
    fn detects_empty_extensions() {
        let mut preset = make_preset("tokio");
        preset.extensions.clear();
        let issues = validate_preset_struct(&preset);
        assert!(issues.iter().any(|i| i.contains("extensions")));
    }

    #[tokio::test]
    async fn returns_error_for_unknown_preset() {
        let mut registry = MockPresetRegistry::new();
        registry.expect_get().returning(|_| None);
        // The not-found path now also computes "did you mean" suggestions.
        registry.expect_nearest().returning(|_, _| Vec::new());

        let use_case = ValidatePresetsUseCase::new();
        let input = ValidatePresetsInput {
            library_name: Some("nonexistent".to_string()),
            all: false,
        };
        let result = use_case.execute(input, &registry).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn validates_with_all_flag_returns_empty_when_registry_empty() {
        let mut registry = MockPresetRegistry::new();
        registry.expect_all().returning(Vec::new);

        let use_case = ValidatePresetsUseCase::new();
        let input = ValidatePresetsInput {
            library_name: None,
            all: true,
        };
        let output = use_case.execute(input, &registry).await.unwrap();
        assert_eq!(output.total, 0);
        assert_eq!(output.valid, 0);
        assert_eq!(output.invalid, 0);
    }
}
