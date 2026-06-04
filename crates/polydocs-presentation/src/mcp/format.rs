pub fn render_chunk_content(
    last_updated: &str,
    age_days: u64,
    staleness_band: &str,
    content: &str,
) -> String {
    // Show the calendar date only. Callers pass `to_rfc3339()` (a full
    // timestamp), which is noisy in an agent-facing header; the leading 10
    // ASCII chars of an RFC3339 string are the `YYYY-MM-DD` date.
    let date = last_updated.get(..10).unwrap_or(last_updated);
    let prefix = format!("[updated: {date}, {age_days} days ago, {staleness_band}]");
    if matches!(staleness_band, "stale" | "outdated") {
        format!("{prefix}\nWARNING: this documentation chunk may be stale.\n\n{content}")
    } else {
        format!("{prefix}\n\n{content}")
    }
}
