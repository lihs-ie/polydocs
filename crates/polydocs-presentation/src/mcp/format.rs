pub fn render_chunk_content(
    last_updated: &str,
    age_days: u64,
    staleness_band: &str,
    content: &str,
) -> String {
    let prefix = format!("[updated: {last_updated}, {age_days} days ago, {staleness_band}]");
    if matches!(staleness_band, "stale" | "outdated") {
        format!("{prefix}\nWARNING: this documentation chunk may be stale.\n\n{content}")
    } else {
        format!("{prefix}\n\n{content}")
    }
}
