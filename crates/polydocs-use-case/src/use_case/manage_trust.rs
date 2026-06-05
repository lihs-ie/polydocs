use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::dto::{ManageTrustInput, ManageTrustOutput, TrustSubcommand};
use crate::error::ManageTrustUseCaseError;

/// File name of the allowlist relative to the polydocs data directory.
const ALLOWLIST_FILENAME: &str = "allowlist.yaml";

/// Current schema version written by `write_origins`.
const ALLOWLIST_VERSION: u32 = 1;

/// Structured allowlist file format (version 1).
///
/// Written by `write_origins`; read back by `read_origins` with backward
/// compatibility for the legacy flat-sequence format.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AllowlistFile {
    pub(crate) version: u32,
    pub(crate) trusted_origins: Vec<String>,
}

/// DD-110: ManageTrustUseCase (UC-003 / REQ-011).
///
/// Manages the origin allowlist stored at `~/.polydocs/allowlist.yaml`.
///
/// The allowlist contains a YAML sequence of origin strings (scheme + host),
/// e.g.  `- https://github.com`.  No `UnitOfWork` is required because all
/// operations are plain filesystem reads/writes.
///
/// Subcommands:
/// - `Add { origin }` — append the origin if not already present.
/// - `Remove { origin }` — remove the origin; error if not present.
/// - `List` — return the current allowlist contents.
pub struct ManageTrustUseCase {
    allowlist_path: PathBuf,
}

impl ManageTrustUseCase {
    /// Creates a new instance using the XDG-compliant allowlist path.
    ///
    /// Migrates from the legacy `~/.polydocs/allowlist.yaml` path when the
    /// XDG path does not yet exist.
    pub fn new() -> Result<Self, ManageTrustUseCaseError> {
        let path = default_allowlist_path()?;

        // Attempt migration from legacy path (ignore errors to avoid breaking
        // users who never had the legacy file).
        let legacy_path = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|home| {
                PathBuf::from(home)
                    .join(".polydocs")
                    .join(ALLOWLIST_FILENAME)
            });
        if let Some(legacy) = legacy_path {
            let _ = migrate_legacy_allowlist(&legacy, &path);
        }

        Ok(Self {
            allowlist_path: path,
        })
    }

    /// Creates a new instance with a custom allowlist path (useful for tests).
    pub fn with_path(allowlist_path: PathBuf) -> Self {
        Self { allowlist_path }
    }

    pub async fn execute(
        &self,
        input: ManageTrustInput,
    ) -> Result<ManageTrustOutput, ManageTrustUseCaseError> {
        match input.subcommand {
            TrustSubcommand::Add { origin } => self.add_origin(origin).await,
            TrustSubcommand::Remove { origin } => self.remove_origin(origin).await,
            TrustSubcommand::List => self.list_origins().await,
        }
    }

    // ── Subcommand implementations ────────────────────────────────────────

    async fn add_origin(
        &self,
        origin: String,
    ) -> Result<ManageTrustOutput, ManageTrustUseCaseError> {
        validate_origin_url(&origin)?;

        let mut origins = self.read_origins()?;
        if !origins.contains(&origin) {
            origins.push(origin.clone());
            self.write_origins(&origins)?;
        }

        Ok(ManageTrustOutput {
            action: "add".to_string(),
            origins: origins.clone(),
            message: format!("Origin '{origin}' added to allowlist."),
        })
    }

    async fn remove_origin(
        &self,
        origin: String,
    ) -> Result<ManageTrustOutput, ManageTrustUseCaseError> {
        validate_origin_url(&origin)?;

        let mut origins = self.read_origins()?;
        let position = origins.iter().position(|o| o == &origin).ok_or_else(|| {
            ManageTrustUseCaseError::NotInAllowlist {
                url: origin.clone(),
            }
        })?;
        origins.remove(position);
        self.write_origins(&origins)?;

        Ok(ManageTrustOutput {
            action: "remove".to_string(),
            origins: origins.clone(),
            message: format!("Origin '{origin}' removed from allowlist."),
        })
    }

    async fn list_origins(&self) -> Result<ManageTrustOutput, ManageTrustUseCaseError> {
        let origins = self.read_origins()?;
        Ok(ManageTrustOutput {
            action: "list".to_string(),
            origins: origins.clone(),
            message: format!("{} origin(s) in allowlist.", origins.len()),
        })
    }

    // ── Filesystem helpers ────────────────────────────────────────────────

    /// Reads the current allowlist.  Returns an empty list when the file does
    /// not yet exist.
    ///
    /// Supports two formats for backward compatibility:
    /// - Legacy flat sequence: `- https://github.com`
    /// - Structured (version 1): `version: 1\ntrusted_origins:\n  - https://github.com`
    ///
    /// Unknown versions are rejected with [`ManageTrustUseCaseError::YamlParse`].
    pub(crate) fn read_origins(&self) -> Result<Vec<String>, ManageTrustUseCaseError> {
        if !self.allowlist_path.exists() {
            return Ok(Vec::new());
        }

        let content = std::fs::read_to_string(&self.allowlist_path)?;

        // Empty file guard (e.g. newly created or truncated).
        if content.trim().is_empty() {
            return Ok(Vec::new());
        }

        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&content)
            .map_err(|error| ManageTrustUseCaseError::YamlParse(error.to_string()))?;

        if value.is_sequence() {
            // Legacy flat format: `- https://github.com`
            let origins: Vec<String> = serde_yaml_ng::from_value(value)
                .map_err(|error| ManageTrustUseCaseError::YamlParse(error.to_string()))?;
            return Ok(origins);
        }

        if value.is_mapping() {
            // Structured format: `version: 1\ntrusted_origins: [...]`
            let file: AllowlistFile = serde_yaml_ng::from_value(value)
                .map_err(|error| ManageTrustUseCaseError::YamlParse(error.to_string()))?;
            if file.version != ALLOWLIST_VERSION {
                return Err(ManageTrustUseCaseError::YamlParse(format!(
                    "unsupported allowlist version: {}",
                    file.version
                )));
            }
            return Ok(file.trusted_origins);
        }

        Err(ManageTrustUseCaseError::YamlParse(
            "unexpected allowlist format".to_string(),
        ))
    }

    /// Writes the allowlist back to disk, creating parent directories if needed.
    ///
    /// Always writes the structured `AllowlistFile` format (version 1).
    pub(crate) fn write_origins(&self, origins: &[String]) -> Result<(), ManageTrustUseCaseError> {
        if let Some(parent) = self.allowlist_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let file = AllowlistFile {
            version: ALLOWLIST_VERSION,
            trusted_origins: origins.to_vec(),
        };
        let content = serde_yaml_ng::to_string(&file)
            .map_err(|error| ManageTrustUseCaseError::YamlParse(error.to_string()))?;

        std::fs::write(&self.allowlist_path, content)?;
        Ok(())
    }
}

impl Default for ManageTrustUseCase {
    fn default() -> Self {
        Self::new().unwrap_or_else(|_| Self {
            allowlist_path: PathBuf::from("allowlist.yaml"),
        })
    }
}

// ── Path helpers ──────────────────────────────────────────────────────────────

/// Returns the XDG-compliant allowlist path.
///
/// Priority: $XDG_CONFIG_HOME/polydocs/allowlist.yaml → ~/.config/polydocs/allowlist.yaml.
fn default_allowlist_path() -> Result<PathBuf, ManageTrustUseCaseError> {
    default_allowlist_path_with(|key| std::env::var(key).ok()).ok_or_else(|| {
        ManageTrustUseCaseError::FileError(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "HOME directory and XDG_CONFIG_HOME are not set",
        ))
    })
}

/// Testable variant: accepts an env-lookup function instead of reading the real env.
fn default_allowlist_path_with<F>(mut env_fn: F) -> Option<PathBuf>
where
    F: FnMut(&str) -> Option<String>,
{
    // XDG_CONFIG_HOME takes priority.
    if let Some(xdg_config_home) = env_fn("XDG_CONFIG_HOME") {
        return Some(
            PathBuf::from(xdg_config_home)
                .join("polydocs")
                .join(ALLOWLIST_FILENAME),
        );
    }

    // Fallback: ~/.config/polydocs/allowlist.yaml
    let home = env_fn("HOME").or_else(|| env_fn("USERPROFILE"))?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("polydocs")
            .join(ALLOWLIST_FILENAME),
    )
}

/// Copies the legacy allowlist to the XDG path when the XDG file does not yet
/// exist. The legacy file is left in place (backward compatibility).
///
/// This is a pure function with no side-effect beyond the filesystem operations.
fn migrate_legacy_allowlist(
    old_path: &PathBuf,
    new_path: &PathBuf,
) -> Result<(), ManageTrustUseCaseError> {
    // Skip if XDG path already contains a file.
    if new_path.exists() {
        return Ok(());
    }
    // Skip if legacy path does not exist either.
    if !old_path.exists() {
        return Ok(());
    }
    // Ensure parent directory exists.
    if let Some(parent) = new_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(old_path, new_path)?;
    Ok(())
}

// ── URL validation ────────────────────────────────────────────────────────────

/// Validates that `origin` looks like a scheme + host URL (not a full path).
///
/// Accepts:
/// - `https://github.com`
/// - `https://gitlab.com`
/// - `http://localhost:8080`
fn validate_origin_url(origin: &str) -> Result<(), ManageTrustUseCaseError> {
    if origin.trim().is_empty() {
        return Err(ManageTrustUseCaseError::InvalidUrl {
            url: origin.to_string(),
        });
    }

    // Must start with a valid scheme.
    if !origin.starts_with("https://") && !origin.starts_with("http://") {
        return Err(ManageTrustUseCaseError::InvalidUrl {
            url: origin.to_string(),
        });
    }

    // The part after scheme must be non-empty.
    let after_scheme = origin
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    if after_scheme.is_empty() {
        return Err(ManageTrustUseCaseError::InvalidUrl {
            url: origin.to_string(),
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::dto::{ManageTrustInput, TrustSubcommand};

    fn make_use_case(dir: &std::path::Path) -> ManageTrustUseCase {
        ManageTrustUseCase::with_path(dir.join("allowlist.yaml"))
    }

    #[tokio::test]
    async fn add_origin_creates_file_and_appends() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Add {
                    origin: "https://github.com".to_string(),
                },
            })
            .await
            .unwrap();

        assert_eq!(output.action, "add");
        assert!(output.origins.contains(&"https://github.com".to_string()));
    }

    #[tokio::test]
    async fn add_origin_idempotent() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        for _ in 0..3 {
            use_case
                .execute(ManageTrustInput {
                    subcommand: TrustSubcommand::Add {
                        origin: "https://github.com".to_string(),
                    },
                })
                .await
                .unwrap();
        }

        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        // Must not contain duplicates.
        let count = output
            .origins
            .iter()
            .filter(|o| o.as_str() == "https://github.com")
            .count();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn remove_existing_origin() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Add {
                    origin: "https://github.com".to_string(),
                },
            })
            .await
            .unwrap();

        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Remove {
                    origin: "https://github.com".to_string(),
                },
            })
            .await
            .unwrap();

        assert_eq!(output.action, "remove");
        assert!(!output.origins.contains(&"https://github.com".to_string()));
    }

    #[tokio::test]
    async fn remove_nonexistent_origin_returns_error() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        let result = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Remove {
                    origin: "https://github.com".to_string(),
                },
            })
            .await;

        assert!(matches!(
            result,
            Err(ManageTrustUseCaseError::NotInAllowlist { .. })
        ));
    }

    #[tokio::test]
    async fn list_returns_empty_when_no_file() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        assert!(output.origins.is_empty());
    }

    // ── XDG path tests ──────────────────────────────────────────────────────

    #[test]
    fn default_path_uses_xdg_config_home() {
        let path = default_allowlist_path_with(|key| match key {
            "XDG_CONFIG_HOME" => Some("/tmp/xdg_config".to_string()),
            _ => None,
        });
        assert_eq!(
            path.unwrap(),
            std::path::PathBuf::from("/tmp/xdg_config/polydocs/allowlist.yaml")
        );
    }

    #[test]
    fn default_path_falls_back_to_home_config() {
        let path = default_allowlist_path_with(|key| match key {
            "HOME" => Some("/home/tester".to_string()),
            _ => None,
        });
        assert_eq!(
            path.unwrap(),
            std::path::PathBuf::from("/home/tester/.config/polydocs/allowlist.yaml")
        );
    }

    #[test]
    fn migration_copies_legacy_file_to_xdg_when_xdg_empty() {
        let tmp = tempdir().unwrap();
        let legacy_path = tmp.path().join("legacy").join("allowlist.yaml");
        let xdg_path = tmp.path().join("xdg").join("allowlist.yaml");
        std::fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        std::fs::write(&legacy_path, "- https://github.com\n").unwrap();

        migrate_legacy_allowlist(&legacy_path, &xdg_path).unwrap();

        assert!(xdg_path.exists(), "XDG path should exist after migration");
        let content = std::fs::read_to_string(&xdg_path).unwrap();
        assert!(content.contains("github.com"));
        // Legacy should still exist (not deleted)
        assert!(legacy_path.exists(), "legacy file must not be deleted");
    }

    #[test]
    fn migration_skips_when_xdg_already_has_file() {
        let tmp = tempdir().unwrap();
        let legacy_path = tmp.path().join("legacy").join("allowlist.yaml");
        let xdg_path = tmp.path().join("xdg").join("allowlist.yaml");
        std::fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(xdg_path.parent().unwrap()).unwrap();
        std::fs::write(&legacy_path, "- https://legacy.com\n").unwrap();
        std::fs::write(&xdg_path, "- https://xdg.com\n").unwrap();

        migrate_legacy_allowlist(&legacy_path, &xdg_path).unwrap();

        // XDG file must remain unchanged
        let content = std::fs::read_to_string(&xdg_path).unwrap();
        assert!(
            content.contains("xdg.com"),
            "XDG file should remain unchanged"
        );
        assert!(
            !content.contains("legacy.com"),
            "Legacy content must not overwrite XDG"
        );
    }

    #[test]
    fn validate_url_rejects_empty() {
        assert!(validate_origin_url("").is_err());
        assert!(validate_origin_url("   ").is_err());
    }

    #[test]
    fn validate_url_rejects_non_http() {
        assert!(validate_origin_url("git@github.com:foo/bar").is_err());
        assert!(validate_origin_url("ftp://example.com").is_err());
    }

    #[test]
    fn validate_url_accepts_https() {
        assert!(validate_origin_url("https://github.com").is_ok());
        assert!(validate_origin_url("http://localhost:8080").is_ok());
    }

    // ── AllowlistFile structured format tests ───────────────────────────────

    #[tokio::test]
    async fn read_new_structured() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        std::fs::write(
            &path,
            "version: 1\ntrusted_origins:\n  - https://github.com\n",
        )
        .unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        assert!(output.origins.contains(&"https://github.com".to_string()));
    }

    #[tokio::test]
    async fn write_produces_version1() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Add {
                    origin: "https://github.com".to_string(),
                },
            })
            .await
            .unwrap();

        let content = std::fs::read_to_string(tmp.path().join("allowlist.yaml")).unwrap();
        assert!(
            content.contains("version: 1"),
            "should contain 'version: 1', got: {content}"
        );
        assert!(
            content.contains("trusted_origins:"),
            "should contain 'trusted_origins:', got: {content}"
        );
    }

    /// Spec §6.1: path-prefix origins (e.g. `https://github.com/owner/`)
    /// can be written directly via `write_origins` / read back via `read_origins`
    /// without going through `add_origin` (which validates via `validate_origin_url`).
    #[test]
    fn roundtrip_path_prefix_origins_matches_spec_6_1() {
        let tmp = tempdir().unwrap();
        let use_case = make_use_case(tmp.path());

        let origins = vec![
            "https://github.com/lihs-ie/".to_string(),
            "https://github.com/axodotdev/".to_string(),
        ];

        use_case.write_origins(&origins).unwrap();

        let read_back = use_case.read_origins().unwrap();
        assert_eq!(read_back.len(), 2);
        assert!(read_back.contains(&"https://github.com/lihs-ie/".to_string()));
        assert!(read_back.contains(&"https://github.com/axodotdev/".to_string()));

        // YAML raw check: file.version == 1
        let content = std::fs::read_to_string(tmp.path().join("allowlist.yaml")).unwrap();
        let file: AllowlistFile = serde_yaml_ng::from_str(&content).unwrap();
        assert_eq!(file.version, 1);
    }

    /// Unknown / typo-ed field in the structured format must be rejected
    /// with YamlParse error (thanks to `#[serde(deny_unknown_fields)]`).
    #[tokio::test]
    async fn unknown_field_rejected() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        // "trusted_origin" is a typo — the correct key is "trusted_origins"
        std::fs::write(
            &path,
            "version: 1\ntrusted_origin:\n  - https://github.com\n",
        )
        .unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        let result = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await;

        assert!(
            matches!(result, Err(ManageTrustUseCaseError::YamlParse(_))),
            "expected YamlParse error for unknown field 'trusted_origin', got: {result:?}"
        );
    }

    #[tokio::test]
    async fn read_legacy_flat_still_works() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        std::fs::write(&path, "- https://github.com\n").unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        assert!(output.origins.contains(&"https://github.com".to_string()));
    }

    #[tokio::test]
    async fn read_empty_file_returns_empty() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        std::fs::write(&path, "").unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        assert!(output.origins.is_empty());
    }

    #[tokio::test]
    async fn unknown_version_rejected() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        std::fs::write(
            &path,
            "version: 2\ntrusted_origins:\n  - https://github.com\n",
        )
        .unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        let result = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await;

        assert!(
            matches!(result, Err(ManageTrustUseCaseError::YamlParse(_))),
            "expected YamlParse error for unknown version, got: {result:?}"
        );
    }

    #[tokio::test]
    async fn legacy_then_add_migrates_to_structured() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        std::fs::write(&path, "- https://github.com\n").unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Add {
                    origin: "https://gitlab.com".to_string(),
                },
            })
            .await
            .unwrap();

        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        assert_eq!(
            output.origins.len(),
            2,
            "expected 2 origins after migrating flat + adding one, got: {:?}",
            output.origins
        );
        assert!(output.origins.contains(&"https://github.com".to_string()));
        assert!(output.origins.contains(&"https://gitlab.com".to_string()));
    }

    #[tokio::test]
    async fn duplicate_not_inflated() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("allowlist.yaml");
        std::fs::write(&path, "- https://github.com\n").unwrap();

        let use_case = ManageTrustUseCase::with_path(path);
        use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::Add {
                    origin: "https://github.com".to_string(),
                },
            })
            .await
            .unwrap();

        let output = use_case
            .execute(ManageTrustInput {
                subcommand: TrustSubcommand::List,
            })
            .await
            .unwrap();

        assert_eq!(
            output.origins.len(),
            1,
            "duplicate add must not inflate count, got: {:?}",
            output.origins
        );
    }
}
