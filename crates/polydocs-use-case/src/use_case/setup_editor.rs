use std::path::PathBuf;

use crate::dto::{EditorDto, SetupEditorInput, SetupEditorOutput};
use crate::error::SetupEditorUseCaseError;

/// DD-106: SetupEditorUseCase (UC-004 MCP server 統合).
///
/// Appends a `polydocs serve` MCP entry to the editor-specific configuration
/// file.  No `UnitOfWork` is needed — the only side-effect is a filesystem
/// write.
///
/// Supported editors (api-spec §4.7 API-015):
/// - `claude-code`  → `~/.claude/settings.json`
/// - `cursor`       → `~/.cursor/mcp.json`
/// - `cline`        → `~/.config/cline/mcp.json`
/// - `codex`        → `~/.codex/mcp.json`
///
/// When `dry_run = true` the config path is returned but no file is written.
pub struct SetupEditorUseCase;

impl SetupEditorUseCase {
    pub fn new() -> Self {
        Self
    }

    pub async fn execute(
        &self,
        input: SetupEditorInput,
    ) -> Result<SetupEditorOutput, SetupEditorUseCaseError> {
        let config_path = resolve_config_path(input.editor)?;
        let config_path_str = config_path.to_string_lossy().to_string();

        if input.dry_run {
            return Ok(SetupEditorOutput {
                modified_config_path: config_path_str,
                message: format!(
                    "[dry-run] Would append polydocs MCP entry to {}",
                    config_path.display()
                ),
            });
        }

        // Ensure parent directory exists.
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let entry_json = polydocs_mcp_entry_json();

        // Append or merge the MCP entry into the config file.
        append_mcp_entry(&config_path, input.editor, &entry_json)?;

        Ok(SetupEditorOutput {
            modified_config_path: config_path_str,
            message: format!(
                "polydocs MCP server entry added to {}",
                config_path.display()
            ),
        })
    }
}

impl Default for SetupEditorUseCase {
    fn default() -> Self {
        Self::new()
    }
}

// ── Config path resolution ────────────────────────────────────────────────────

fn resolve_config_path(editor: EditorDto) -> Result<PathBuf, SetupEditorUseCaseError> {
    let home = home_directory()?;
    let path = match editor {
        EditorDto::ClaudeCode => home.join(".claude").join("settings.json"),
        EditorDto::Cursor => home.join(".cursor").join("mcp.json"),
        EditorDto::Cline => home.join(".config").join("cline").join("mcp.json"),
        EditorDto::Codex => home.join(".codex").join("mcp.json"),
    };
    Ok(path)
}

fn home_directory() -> Result<PathBuf, SetupEditorUseCaseError> {
    // Use HOME env var (Unix) or USERPROFILE (Windows).
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| {
            SetupEditorUseCaseError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "HOME directory not set",
            ))
        })
}

// ── MCP entry JSON ────────────────────────────────────────────────────────────

/// Returns the JSON object fragment for the `polydocs` MCP server entry.
fn polydocs_mcp_entry_json() -> String {
    r#"{
  "command": "polydocs",
  "args": ["serve"],
  "type": "stdio"
}"#
    .to_string()
}

// ── Per-editor config file write ──────────────────────────────────────────────

/// Reads the existing config (if any), merges the `polydocs` MCP entry, and
/// writes back.  Each editor uses a slightly different JSON schema.
fn append_mcp_entry(
    path: &PathBuf,
    editor: EditorDto,
    _entry_json: &str,
) -> Result<(), SetupEditorUseCaseError> {
    // Read the current file content (or start from an empty object).
    let current_content = if path.exists() {
        std::fs::read_to_string(path)?
    } else {
        "{}".to_string()
    };

    let mut root: serde_json::Value = serde_json::from_str(&current_content)
        .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));

    let polydocs_entry: serde_json::Value = serde_json::json!({
        "command": "polydocs",
        "args": ["serve"],
        "type": "stdio"
    });

    match editor {
        EditorDto::ClaudeCode => {
            // ~/.claude/settings.json: { "mcpServers": { "polydocs": { ... } } }
            let mcp_servers = root
                .get_mut("mcpServers")
                .and_then(|v| v.as_object_mut())
                .map(|object| {
                    object.insert("polydocs".to_string(), polydocs_entry.clone());
                    // Return a dummy value to indicate success; we mutate in-place.
                });
            if mcp_servers.is_none() {
                // Create the key.
                root["mcpServers"] = serde_json::json!({ "polydocs": polydocs_entry });
            }
        }
        EditorDto::Cursor | EditorDto::Cline | EditorDto::Codex => {
            // mcp.json: { "mcpServers": { "polydocs": { ... } } }
            let mcp_servers = root
                .get_mut("mcpServers")
                .and_then(|v| v.as_object_mut())
                .map(|object| {
                    object.insert("polydocs".to_string(), polydocs_entry.clone());
                });
            if mcp_servers.is_none() {
                root["mcpServers"] = serde_json::json!({ "polydocs": polydocs_entry });
            }
        }
    }

    let updated = serde_json::to_string_pretty(&root)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;

    std::fs::write(path, updated).map_err(|_| SetupEditorUseCaseError::ConfigNotWritable {
        path: path.to_string_lossy().to_string(),
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dry_run_does_not_write_file() {
        let use_case = SetupEditorUseCase::new();
        let input = SetupEditorInput {
            editor: EditorDto::ClaudeCode,
            dry_run: true,
        };
        let output = use_case.execute(input).await.unwrap();
        assert!(output.message.contains("[dry-run]"));
        assert!(output.modified_config_path.contains(".claude"));
    }

    #[test]
    fn polydocs_entry_json_is_valid() {
        let json_str = polydocs_mcp_entry_json();
        let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed["command"], "polydocs");
        assert_eq!(parsed["args"][0], "serve");
    }
}
