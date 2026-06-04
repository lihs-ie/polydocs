/// Aggregated metrics summary returned by `DocStore::get_metrics_summary`.
///
/// Covers the most recent `window_hours` hours of `metrics_events` records.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricsSummary {
    /// Total number of search events in the window.
    pub search_count: u64,
    /// Mean latency across all search events (ms). `0.0` when `search_count == 0`.
    pub avg_latency_ms: f64,
    /// 95th-percentile latency across all search events (ms). `0.0` when `search_count == 0`.
    pub p95_latency_ms: f64,
    /// Total number of events with `status = 'error'` (any `event_type`) in the window.
    pub index_error_count: u64,
}
