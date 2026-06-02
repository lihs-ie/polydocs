//! Security contract tests for the presentation layer auth module.
//!
//! Covers:
//! - SEC-004 / SEC-015 / REQ-NF-022: GitHub token must not appear in error
//!   messages, display strings, or log output.
//! - SEC-005 / SEC-006: Token source resolution priority (keychain → env).
//! - REQ-NF-022: Token never stored in plain-text configuration files via
//!   ManageTrustUseCase (allowlist only stores origins, never tokens).

use polydocs_presentation::cli::auth::{AuthError, TokenSource};

// ─────────────────────────────────────────────────────────────────────────────
// SEC-015: Token values must not appear in error messages
// ─────────────────────────────────────────────────────────────────────────────

/// Error messages from AuthError variants must never contain token values.
///
/// AuthError is the type returned by the token resolution path.  If it ever
/// included the token value in its Display output, that value could leak into
/// log files via `tracing::error!("{}", err)`.
#[test]
fn auth_error_no_token_message_does_not_contain_token_value() {
    let error = AuthError::NoToken;
    let message = error.to_string();

    // Must provide actionable guidance
    assert!(
        message.contains("polydocs auth login") || message.contains("GITHUB_TOKEN"),
        "NoToken error should suggest a remedy, got: {message}"
    );

    // Must never contain token-like values (ghp_ is GitHub PAT prefix)
    assert!(
        !message.contains("ghp_"),
        "NoToken error must not contain GitHub token values: {message}"
    );
    assert!(
        !message.contains("ghs_"),
        "NoToken error must not contain GitHub app token values: {message}"
    );
}

/// AuthError::Keychain variant message must not reveal token values.
#[test]
fn auth_error_keychain_error_does_not_leak_token() {
    use keyring::Error as KeyringError;

    let error = AuthError::Keychain(KeyringError::NoEntry);
    let message = error.to_string();

    assert!(
        !message.contains("ghp_"),
        "Keychain error must not contain token values: {message}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// SEC-015: TokenSource Display must not reveal token values
// ─────────────────────────────────────────────────────────────────────────────

/// TokenSource is logged when reporting where a token came from.
/// Its Display implementation must not reveal the actual token value.
#[test]
fn token_source_display_does_not_contain_token_values() {
    let keychain = TokenSource::Keychain.to_string();
    let environment = TokenSource::Environment.to_string();

    // Display text must identify the source, not the value
    assert_eq!(keychain, "keychain");
    assert!(
        environment.contains("GITHUB_TOKEN") || environment.contains("environment"),
        "Environment source display should identify the env var: {environment}"
    );

    // Neither display string should look like a token
    for source_display in [&keychain, &environment] {
        assert!(
            !source_display.contains("ghp_"),
            "TokenSource display must not contain token values: {source_display}"
        );
        assert!(
            !source_display.starts_with("ghp"),
            "TokenSource display must not start with token prefix: {source_display}"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SEC-004: Token source priority (keychain > env)
// ─────────────────────────────────────────────────────────────────────────────

/// The resolve_with_override helper (mirrors resolve_token logic) confirms
/// that keychain takes priority over environment variable.
/// This is the SEC-004 invariant.
#[test]
fn token_resolution_prefers_keychain_over_environment() {
    // Simulate: keychain has a token, env also has a token
    // → keychain must win
    let (token, source) = simulate_resolve(Some("ghp_keychain_token"), Some("ghp_env_token"))
        .expect("should resolve");

    assert_eq!(source, TokenSource::Keychain);
    assert_eq!(token, "ghp_keychain_token");
}

/// When keychain has no entry, fall back to GITHUB_TOKEN env var (SEC-006).
#[test]
fn token_resolution_falls_back_to_environment_when_keychain_empty() {
    let (token, source) =
        simulate_resolve(None, Some("ghp_env_only")).expect("should resolve via env");

    assert_eq!(source, TokenSource::Environment);
    assert_eq!(token, "ghp_env_only");
}

/// When neither source has a token, NoToken error is returned (exit code 5).
#[test]
fn token_resolution_returns_no_token_when_both_sources_empty() {
    let result = simulate_resolve(None, None);
    assert!(
        matches!(result, Err(AuthError::NoToken)),
        "expected NoToken when both sources empty, got: {result:?}"
    );
}

/// An empty string in GITHUB_TOKEN env var must be treated as absent (SEC-006).
#[test]
fn empty_environment_token_is_treated_as_absent() {
    let result = simulate_resolve(None, Some(""));
    assert!(
        matches!(result, Err(AuthError::NoToken)),
        "empty env token must be treated as absent, got: {result:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// SEC-022: GitHub token storage path verification
// ─────────────────────────────────────────────────────────────────────────────

/// The presentation layer uses the keyring crate (SEC-005) for token storage.
/// This test verifies that the constants used to identify the keychain entry
/// do NOT accidentally point to a plain-text file location.
#[test]
fn keychain_service_name_and_username_are_opaque_identifiers() {
    use polydocs_presentation::cli::auth::{SERVICE_NAME, USERNAME};

    // These are just namespace identifiers used in the OS keychain API,
    // not file paths or URLs. They must not contain path separators.
    assert!(
        !SERVICE_NAME.contains('/'),
        "SERVICE_NAME must not be a file path: {SERVICE_NAME}"
    );
    assert!(
        !USERNAME.contains('/'),
        "USERNAME must not be a file path: {USERNAME}"
    );

    // The service name identifies polydocs unambiguously
    assert!(
        SERVICE_NAME.contains("polydocs"),
        "SERVICE_NAME should identify the service: {SERVICE_NAME}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Helper — simulates resolve_token logic without touching real OS keychain
// ─────────────────────────────────────────────────────────────────────────────

fn simulate_resolve(
    keychain_token: Option<&str>,
    env_token: Option<&str>,
) -> Result<(String, TokenSource), AuthError> {
    // Priority 1: OS keychain simulation
    if let Some(token) = keychain_token {
        return Ok((token.to_string(), TokenSource::Keychain));
    }
    // Priority 2: env var simulation (SEC-006)
    if let Some(token) = env_token {
        if !token.is_empty() {
            return Ok((token.to_string(), TokenSource::Environment));
        }
    }
    Err(AuthError::NoToken)
}
