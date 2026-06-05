/// Logging initializer for polydocs.
///
/// Configures `tracing-subscriber` with:
/// - `POLYDOCS_LOG` environment variable for level control (default: `info`).
/// - `POLYDOCS_LOG_FORMAT=text` for human-readable output; JSON is the default.
///
/// Required structured fields (system-design.md §9.3 / REQ-NF-050):
/// - `timestamp` — ISO 8601 timestamp (provided by `tracing-subscriber` JSON layer).
/// - `level` — log level string.
/// - `library` — library identifier when applicable (caller adds via `tracing::field`).
/// - `event_type` — event classification string (caller adds).
/// - `latency_ms` — latency in milliseconds for search/index events (caller adds).
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

/// Initialize the global tracing subscriber.
///
/// Must be called once at program startup, before any other logging.
/// Subsequent calls are no-ops (init is idempotent via `try_init`).
pub fn init_logging() {
    let log_level = std::env::var("POLYDOCS_LOG").unwrap_or_else(|_| "info".to_string());
    let log_format = std::env::var("POLYDOCS_LOG_FORMAT").unwrap_or_default();

    let filter = EnvFilter::try_new(&log_level).unwrap_or_else(|_| EnvFilter::new("info"));

    if log_format.eq_ignore_ascii_case("text") {
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer().with_target(true))
            .try_init();
    } else {
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer().json())
            .try_init();
    }
}
