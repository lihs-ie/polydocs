//! AsciiDoc parser that shells out to `asciidoctor -b docbook5`.
//!
//! # Security
//! - SEC-010: Arguments are passed via `Command::arg()` — no shell interpretation.
//! - SEC-016: `env_clear()` is applied before spawning so that `GITHUB_TOKEN`
//!   and other parent-process secrets are never forwarded to the subprocess.
//!   Only `PATH` is restored selectively.
//!
//! # Binary availability
//! When `asciidoctor` is not found in `PATH`, the parser returns
//! [`ParserError::AdaptorMissing`] immediately without propagating the OS error.
//!
//! # Timeout
//! The subprocess is given **10 seconds** to produce output.  Exceeding this
//! limit returns [`ParserError::Timeout`].

use std::time::Duration;

use async_trait::async_trait;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

use polydocs_domain::{DocsPath, ParsedDocument, Parser, ParserError};

use super::adoc_mapper::AdocMapper;

/// AsciiDoc parser backed by the `asciidoctor` binary.
#[derive(Debug, Default, Clone, Copy)]
pub struct AdocParser;

#[async_trait]
impl Parser for AdocParser {
    async fn parse(&self, content: &str, path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        run_asciidoctor(content, path, &current_path_value()).await
    }

    fn supported_extension(&self) -> &str {
        "adoc"
    }
}

// ---------------------------------------------------------------------------
// Core implementation
// ---------------------------------------------------------------------------

/// Returns the current `PATH` environment variable value.
fn current_path_value() -> String {
    std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".to_string())
}

/// Inner implementation that accepts an explicit `path_env` string.
///
/// Separating the PATH value from `parse()` allows unit tests to inject an
/// empty string and verify the `AdaptorMissing` path without polluting the
/// public API with test-only methods.
async fn run_asciidoctor(
    content: &str,
    _path: &DocsPath,
    path_env: &str,
) -> Result<ParsedDocument, ParserError> {
    // Spawn asciidoctor with:
    //   - input from stdin
    //   - output to stdout (- as output file)
    //   - docbook5 backend
    //   - SEC-010: each argument is a separate arg(), never shell-interpreted
    //   - SEC-016: env_clear() + selective PATH restore
    //
    // kill_on_drop(true): if the 10-second timeout fires, the `timeout` future
    // is dropped.  `wait_with_output()` consumes `child`, so when the future
    // holding `child` is dropped, `kill_on_drop` sends SIGKILL automatically.
    // Without this, a runaway asciidoctor process would become a zombie.
    let mut child = Command::new("asciidoctor")
        .args(["-b", "docbook5", "-o", "-", "-"])
        .env_clear()
        .env("PATH", path_env)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ParserError::AdaptorMissing {
                    binary: "asciidoctor".to_string(),
                }
            } else {
                ParserError::ParseFailed {
                    reason: format!("failed to spawn asciidoctor: {e}"),
                }
            }
        })?;

    // Write content to stdin
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(content.as_bytes())
            .await
            .map_err(|e| ParserError::ParseFailed {
                reason: format!("failed to write to asciidoctor stdin: {e}"),
            })?;
        // stdin is dropped here, closing the pipe and signalling EOF to asciidoctor
    }

    // Wait for the process with a 10-second timeout.
    // On timeout: the Elapsed error is mapped to ParserError::Timeout, then the
    // future (and therefore `child`) is dropped — kill_on_drop sends SIGKILL.
    let output = timeout(Duration::from_secs(10), child.wait_with_output())
        .await
        .map_err(|_| ParserError::Timeout { seconds: 10 })?
        .map_err(|e| ParserError::ParseFailed {
            reason: format!("failed to wait for asciidoctor: {e}"),
        })?;

    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        return Err(ParserError::SubprocessFailed { code, stderr });
    }

    // Feed stdout (DocBook5 XML) to the mapper
    AdocMapper::docbook_to_parsed_document(&output.stdout)
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify that `current_path_value()` returns a non-empty string.
    ///
    /// On any Unix system where tests run, PATH must be set.  This exercises
    /// the production PATH-resolution path so it is not dead code.
    #[test]
    fn current_path_value_returns_non_empty_string() {
        let path = current_path_value();
        assert!(!path.is_empty(), "current_path_value() should not be empty");
    }

    /// Verify that spawning asciidoctor with an empty PATH yields
    /// `AdaptorMissing` — this exercises the full `run_asciidoctor` path
    /// including `env_clear()` + selective PATH restore + NotFound mapping.
    #[tokio::test]
    async fn run_asciidoctor_returns_adaptor_missing_when_path_is_empty() {
        let path = DocsPath::new("docs/test.adoc").unwrap();
        let result = run_asciidoctor("= Title\n\nContent.\n", &path, "").await;
        assert!(
            matches!(result, Err(ParserError::AdaptorMissing { ref binary }) if binary == "asciidoctor"),
            "expected AdaptorMissing{{binary: \"asciidoctor\"}}, got: {result:?}"
        );
    }
}
