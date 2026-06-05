use serde::{Deserialize, Serialize};

// ─────────────────────────────────────────────
// UC-001: SearchUseCase (DD-101)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SearchInput {
    pub query: String,
    /// None = search across all libraries.
    pub library: Option<String>,
    /// Default 5, max 20.
    pub limit: Option<usize>,
    /// Default Hybrid.
    pub mode: Option<SearchModeDto>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchModeDto {
    Hybrid,
    Keyword,
    Semantic,
}

#[derive(Debug, Serialize)]
pub struct SearchOutput {
    pub results: Vec<SearchResultItem>,
}

#[derive(Debug, Serialize)]
pub struct SearchResultItem {
    /// Numeric document id (`documents.id`); pass to the read tool to fetch the
    /// full chunk.
    pub doc_id: i64,
    pub library: String,
    pub path: String,
    pub chunk_index: u32,
    pub title: String,
    pub url: String,
    /// Raw chunk content. The presentation layer renders the staleness header
    /// (see `render_chunk_content`); the use case no longer prepends it, so the
    /// MCP `search` and `read` tools render it once and identically.
    pub content: String,
    /// ISO 8601 date of last document update.
    pub last_updated: String,
    pub age_days: u64,
    /// "fresh" | "recent" | "stale" | "outdated"
    pub staleness_band: String,
    pub is_latest: bool,
    pub commits_behind: u64,
    pub function_signatures: Vec<String>,
    /// Detected source language of the document (e.g. "rust", "python"), or
    /// `None` when the parser could not classify it. Surfaced so an agent can
    /// prefer language-matched snippets.
    pub language: Option<String>,
    /// `true` when the chunk is primarily a code block rather than prose, so an
    /// agent can favour copy-pasteable snippets.
    pub is_code: bool,
    pub score: f64,
}

// ─────────────────────────────────────────────
// UC-002: AddLibraryUseCase / DD-103: AddLibraryManualUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct AddLibraryInput {
    /// Explicit library identifier supplied by the caller.
    /// When `Some`, overrides the identifier derived from the URL or preset.
    pub library_identifier: Option<String>,
    /// Preset name; when `None` a URL must be supplied instead.
    pub preset_name: Option<String>,
    /// Repository URL (required when `preset_name` is `None`).
    pub url: Option<String>,
    pub branch: Option<String>,
    pub docs_path: Option<String>,
    pub base_url: Option<String>,
    pub version: Option<String>,
    pub extensions: Option<Vec<String>>,
    pub no_embed: bool,
}

#[derive(Debug, Serialize)]
pub struct AddLibraryOutput {
    pub library_identifier: String,
    pub indexed_doc_count: u64,
    /// Number of source files skipped during indexing (oversized / non-UTF8 /
    /// binary / invalid-path / parser-rejecting). A non-zero value means the
    /// library was indexed in a soft-degraded mode rather than aborting.
    pub skipped_file_count: u64,
    pub elapsed_ms: u64,
}

// ─────────────────────────────────────────────
// UC-005: SyncLibraryUseCase (DD-105)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SyncLibraryInput {
    /// Target library name. When `None`, all indexed libraries are synced.
    pub library_name: Option<String>,
    /// Force a full rebuild even if `last_synced_sha` matches the remote HEAD.
    pub force: bool,
    /// Skip embedding (FTS5-only index update).
    pub no_embed: bool,
}

#[derive(Debug, Serialize)]
pub struct SyncLibraryOutput {
    pub synced_libraries: Vec<LibrarySyncResult>,
}

#[derive(Debug, Serialize)]
pub struct LibrarySyncResult {
    pub library: String,
    pub changed_file_count: u64,
    pub added_chunk_count: i64,
    /// Number of file paths removed in this sync (files deleted from the
    /// repository at the new SHA). One file may have had multiple chunks; this
    /// field counts files, not chunks.
    pub removed_file_count: u64,
    pub new_sha: String,
    /// Number of source files skipped during this sync (oversized / non-UTF8 /
    /// binary / invalid-path / parser-rejecting). A skipped file that was part
    /// of the diff silently drops out of `changed_file_count`; this field
    /// disambiguates that case for reconciliation.
    pub skipped_file_count: u64,
    pub elapsed_ms: u64,
}

// ─────────────────────────────────────────────
// CheckOutdatedUseCase (`polydocs outdated` — remote freshness check)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CheckOutdatedInput {
    /// Target library name. When `None`, all indexed libraries are checked.
    pub library_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CheckOutdatedOutput {
    pub libraries: Vec<LibraryFreshnessResult>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LibraryFreshnessResult {
    pub library: String,
    /// `false` when the library has never been synced (nothing to compare
    /// against); the other fields are defaults and no remote call was made.
    pub checked: bool,
    /// `true` when the indexed `last_synced_sha` equals the observed origin HEAD.
    pub is_latest: bool,
    /// Number of `docs_path`-touching commits the index is behind origin HEAD.
    pub commits_behind: u64,
    /// Origin HEAD SHA observed during this check, or `None` when not checked.
    pub origin_head_sha: Option<String>,
    /// The indexed SHA the check compared against, or `None` when never synced.
    pub last_synced_sha: Option<String>,
}

// ─────────────────────────────────────────────
// DD-104: ListLibrariesUseCase (UC-004 / UC-010)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct ListLibrariesInput {
    pub format: Option<OutputFormatDto>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormatDto {
    Text,
    Json,
}

#[derive(Debug, Serialize)]
pub struct ListLibrariesOutput {
    pub libraries: Vec<LibrarySummaryItem>,
}

#[derive(Debug, Serialize)]
pub struct LibrarySummaryItem {
    pub name: String,
    pub version: Option<String>,
    /// Total number of indexed document chunks in this library. Named
    /// `total_chunks` so the CLI `list --format json` output and the MCP
    /// `list_libraries` tool agree (api-spec §3.4 mandates `total_chunks`).
    /// Distinct from the read tool's per-file `chunk_count`.
    pub total_chunks: u64,
    /// ISO 8601 timestamp of last index run, or `None` if never synced.
    pub last_indexed: Option<String>,
    /// Number of commits the local index is behind the remote HEAD.
    /// `0` when up to date or unknown.
    pub commits_behind: u64,
    /// Age in days of the oldest document in this library, or `None` if unknown.
    pub oldest_age_days: Option<u64>,
    /// "fresh" | "recent" | "stale" | "outdated" derived from `oldest_age_days`.
    /// Defaults to "fresh" when `oldest_age_days` is unknown.
    pub staleness_band: String,
    /// One-line human-readable summary, surfaced so an agent can disambiguate
    /// libraries. `None` when the library was added without a preset
    /// description.
    pub description: Option<String>,
    /// Free-form search keywords aiding discovery, in their stored order.
    pub keywords: Vec<String>,
}

// ─────────────────────────────────────────────
// DD-106: SetupEditorUseCase (UC-004 MCP 設定生成)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SetupEditorInput {
    pub editor: EditorDto,
    /// When `true`, preview the change without writing to disk.
    pub dry_run: bool,
}

/// The four supported editor integrations (api-spec §4.7 API-015).
#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EditorDto {
    ClaudeCode,
    Cursor,
    Cline,
    Codex,
}

#[derive(Debug, Serialize)]
pub struct SetupEditorOutput {
    pub modified_config_path: String,
    pub message: String,
}

// ─────────────────────────────────────────────
// DD-107: GetMetricsUseCase (UC-007 / UC-010)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct GetMetricsInput {
    pub format: Option<MetricsFormatDto>,
}

/// Output format for `polydocs metrics`.
/// v1 supports JSON only; `Prometheus` is accepted but returns an error.
#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MetricsFormatDto {
    Json,
    Prometheus,
}

#[derive(Debug, Serialize)]
pub struct GetMetricsOutput {
    pub search_count_24h: u64,
    pub avg_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub index_error_count_24h: u64,
    pub library_stats: Vec<LibraryMetricItem>,
}

#[derive(Debug, Serialize)]
pub struct LibraryMetricItem {
    pub library: String,
    pub chunk_count: u64,
    /// ISO 8601 timestamp of last index run.
    pub last_indexed: Option<String>,
    /// HEAD SHA recorded at last sync.
    pub last_synced_sha: Option<String>,
}

// ─────────────────────────────────────────────
// DD-108: ValidatePresetsUseCase (UC-008)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct ValidatePresetsInput {
    /// Validate only this preset. When `None` all presets are validated.
    pub library_name: Option<String>,
    pub all: bool,
}

#[derive(Debug, Serialize)]
pub struct ValidatePresetsOutput {
    pub total: u64,
    pub valid: u64,
    pub invalid: u64,
    pub results: Vec<PresetValidationResult>,
}

#[derive(Debug, Serialize)]
pub struct PresetValidationResult {
    pub preset_name: String,
    pub valid: bool,
    pub issues: Vec<String>,
}

// ─────────────────────────────────────────────
// DD-109: EvalRetrievalUseCase (UC-007 / UC-009)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct EvalRetrievalInput {
    pub library_name: Option<String>,
    pub questions_path: Option<std::path::PathBuf>,
    pub grid_search: bool,
    /// When `true`, ignore `questions_path` and synthesize the question set from
    /// the indexed corpus of the targeted (or all) libraries, so the harness
    /// generalizes to any indexed library without a hand-authored fixture.
    #[serde(default)]
    pub auto: bool,
    pub format: Option<OutputFormatDto>,
}

#[derive(Debug, Serialize)]
pub struct EvalRetrievalOutput {
    pub top1_hit_rate: f64,
    pub top3_hit_rate: f64,
    pub top10_hit_rate: f64,
    /// top-1 hit rate for FTS5-only keyword search (baseline for v1 goal).
    pub fts5_top1_hit_rate: f64,
    pub p50_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub question_count: u64,
    pub best_rrf_params: Option<RrfParamsDto>,
    /// Per-library breakdown of hit rates.
    pub per_library: Vec<EvalLibraryResult>,
    /// True if hybrid top1 ≥ FTS5 top1 + 5pp (v1 success criterion).
    pub v1_goal_achieved: bool,
}

#[derive(Debug, Serialize)]
pub struct EvalLibraryResult {
    pub library: String,
    pub question_count: u64,
    pub top1_hit_rate: f64,
    pub top3_hit_rate: f64,
    pub top10_hit_rate: f64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RrfParamsDto {
    pub alpha: f64,
    pub beta: f64,
    pub k: f64,
}

// ─────────────────────────────────────────────
// DD-110: ManageTrustUseCase (UC-003 / REQ-011)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ManageTrustInput {
    pub subcommand: TrustSubcommand,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TrustSubcommand {
    Add { origin: String },
    Remove { origin: String },
    List,
}

#[derive(Debug, Serialize)]
pub struct ManageTrustOutput {
    pub action: String,
    pub origins: Vec<String>,
    pub message: String,
}

// ─────────────────────────────────────────────
// DD-111: ReadDocumentUseCase (UC-001 / UC-004 MCP read tool)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ReadDocumentInput {
    /// Lookup by numeric document id (DB AUTOINCREMENT).
    pub doc_id: Option<i64>,
    /// Alternative lookup: library name.
    pub library: Option<String>,
    /// Alternative lookup: relative file path.
    pub path: Option<String>,
    /// Alternative lookup: chunk index within the file. Optional in the
    /// `(library, path)` lookup; defaults to `0` (the first chunk of the file)
    /// when omitted.
    pub chunk_index: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct ReadDocumentOutput {
    pub library: String,
    pub path: String,
    pub chunk_index: u32,
    pub title: String,
    pub url: String,
    pub content: String,
    /// ISO 8601 date of last document update.
    pub last_updated: String,
    pub age_days: u64,
    /// "fresh" | "recent" | "stale" | "outdated"
    pub staleness_band: String,
    pub is_latest: bool,
    pub commits_behind: u64,
    pub function_signatures: Vec<String>,
    /// Detected source language of the document (e.g. "rust", "python"), or
    /// `None` when the parser could not classify it.
    pub language: Option<String>,
    /// `true` when the document is primarily a code block rather than prose.
    pub is_code: bool,
    /// Total number of chunks for this document's file path in this library.
    pub chunk_count: u64,
}
