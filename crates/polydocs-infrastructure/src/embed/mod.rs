/// Embedding infrastructure module for polydocs.
///
/// Provides `CandleEmbedder` (all-MiniLM-L6-v2, 384 dim) and `NullEmbedder`
/// (FTS5-only degraded mode) as Infrastructure implementations of the `Embedder`
/// domain trait (DD-056 / DD-118).
///
/// Model files are expected at `$XDG_DATA_HOME/polydocs/models/all-MiniLM-L6-v2/`
/// per infrastructure.md §7.3 (設計判断 #10).
///
/// Model download is handled by `HuggingFaceModelDownloader` (DD-205):
/// - Downloads on first use from HuggingFace Hub.
/// - Skips download when cached files are present.
/// - Returns `EmbedderError::Unavailable` when `POLYDOCS_OFFLINE=1`.
mod bert_model;
mod downloader;
mod embedder;
mod model_path;

pub use downloader::HuggingFaceModelDownloader;
pub use embedder::{CandleEmbedder, NullEmbedder};
pub use model_path::{mini_lm_model_directory, model_directory};
