/// CandleEmbedder: Infrastructure implementation of the `Embedder` trait.
///
/// Uses all-MiniLM-L6-v2 (384 dim) with candle-core for inference and tokenizers
/// for BERT tokenization. Implements DD-118 from infrastructure.md §8.4.
///
/// Model files must be present at `$XDG_DATA_HOME/polydocs/models/all-MiniLM-L6-v2/`.
/// Model loading happens once at construction time.
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use candle_core::{Device, Tensor};
use polydocs_domain::domain::port::{Embedder, EmbedderError};
use polydocs_domain::domain::value_object::Embedding;

use super::bert_model::{BertConfig, BertWeights, bert_forward, mean_pooling, normalize_l2};
use super::downloader::HuggingFaceModelDownloader;

/// all-MiniLM-L6-v2 model file name inside the model directory.
const MODEL_FILE_NAME: &str = "model.safetensors";

/// Tokenizer config file name inside the model directory.
const TOKENIZER_FILE_NAME: &str = "tokenizer.json";

/// Maximum sequence length for the BERT tokenizer.
const MAX_SEQUENCE_LENGTH: usize = 512;

/// Maximum number of texts processed in a single BERT forward pass.
///
/// `embed_batch` splits its input into windows of this size so the peak tensor
/// is `(EMBED_SUB_BATCH_SIZE x MAX_SEQUENCE_LENGTH)` instead of
/// `(N_chunks x MAX_SEQUENCE_LENGTH)`. This caps peak memory / avoids OOM and
/// throughput collapse on large corpora (REQ-NF-003) while producing identical
/// per-input vectors and preserving input order.
const EMBED_SUB_BATCH_SIZE: usize = 48;

/// Infrastructure implementation of `Embedder` using candle-core and all-MiniLM-L6-v2.
///
/// Thread-safe: model and tokenizer are wrapped in `Arc` and `CandleEmbedder` is `Send + Sync`.
pub struct CandleEmbedder {
    weights: Arc<BertWeights>,
    tokenizer: Arc<tokenizers::Tokenizer>,
    config: Arc<BertConfig>,
    device: Device,
}

impl CandleEmbedder {
    /// Creates a new `CandleEmbedder` by loading the all-MiniLM-L6-v2 model from `model_directory`.
    ///
    /// Expects `model_directory` to contain:
    /// - `model.safetensors` (model weights)
    /// - `tokenizer.json` (HuggingFace tokenizers format)
    ///
    /// Returns `EmbedderError::ModelNotFound` if either file is missing.
    pub fn new(model_directory: &Path) -> Result<Self, EmbedderError> {
        let model_path = model_directory.join(MODEL_FILE_NAME);
        let tokenizer_path = model_directory.join(TOKENIZER_FILE_NAME);

        if !model_path.exists() {
            return Err(EmbedderError::ModelNotFound {
                path: model_path.to_string_lossy().into_owned(),
            });
        }
        if !tokenizer_path.exists() {
            return Err(EmbedderError::ModelNotFound {
                path: tokenizer_path.to_string_lossy().into_owned(),
            });
        }

        let device = Device::Cpu;
        let weights = BertWeights::load(&model_path, &device)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        let tokenizer = tokenizers::Tokenizer::from_file(&tokenizer_path)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        Ok(Self {
            weights: Arc::new(weights),
            tokenizer: Arc::new(tokenizer),
            config: Arc::new(BertConfig::all_mini_lm_l6_v2()),
            device,
        })
    }

    /// Creates a new `CandleEmbedder`, downloading model files first if necessary.
    ///
    /// Uses [`HuggingFaceModelDownloader`] to ensure `model_directory` contains
    /// `model.safetensors` and `tokenizer.json` before loading them.
    ///
    /// Returns `EmbedderError::Unavailable` when `POLYDOCS_OFFLINE=1` is set and
    /// the model has not been cached yet.
    pub async fn with_download(model_directory: &Path) -> Result<Self, EmbedderError> {
        let downloader = HuggingFaceModelDownloader::new()?;
        downloader.ensure_model_files(model_directory).await?;
        Self::new(model_directory)
    }

    /// Tokenizes a single text, truncating to `MAX_SEQUENCE_LENGTH`.
    fn tokenize_single(
        tokenizer: &tokenizers::Tokenizer,
        text: &str,
    ) -> Result<tokenizers::Encoding, EmbedderError> {
        let mut encoding = tokenizer
            .encode(text, true)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;
        if encoding.get_ids().len() > MAX_SEQUENCE_LENGTH {
            encoding.truncate(
                MAX_SEQUENCE_LENGTH,
                0,
                tokenizers::TruncationDirection::Right,
            );
        }
        Ok(encoding)
    }

    /// Runs inference on a batch of pre-tokenized encodings and returns embeddings.
    fn run_batch_inference(
        weights: &BertWeights,
        tokenizer: &tokenizers::Tokenizer,
        config: &BertConfig,
        device: &Device,
        texts: &[&str],
    ) -> Result<Vec<Embedding>, EmbedderError> {
        if texts.is_empty() {
            return Ok(vec![]);
        }

        let encodings: Vec<tokenizers::Encoding> = texts
            .iter()
            .map(|text| Self::tokenize_single(tokenizer, text))
            .collect::<Result<Vec<_>, _>>()?;

        // Find the maximum sequence length for padding.
        let max_length = encodings
            .iter()
            .map(|encoding| encoding.get_ids().len())
            .max()
            .unwrap_or(1)
            .max(1);

        let batch_size = encodings.len();

        // Build padded tensors for input_ids, attention_mask, token_type_ids.
        let mut input_ids_flat = Vec::with_capacity(batch_size * max_length);
        let mut attention_mask_flat = Vec::with_capacity(batch_size * max_length);
        let mut token_type_ids_flat = Vec::with_capacity(batch_size * max_length);

        for encoding in &encodings {
            let ids = encoding.get_ids();
            let length = ids.len();

            input_ids_flat.extend(ids.iter().copied());
            attention_mask_flat.extend(vec![1u32; length]);
            token_type_ids_flat.extend(encoding.get_type_ids().iter().copied());

            // Pad to max_length
            let padding = max_length - length;
            input_ids_flat.extend(vec![0u32; padding]);
            attention_mask_flat.extend(vec![0u32; padding]);
            token_type_ids_flat.extend(vec![0u32; padding]);
        }

        let input_ids = Tensor::from_vec(input_ids_flat, (batch_size, max_length), device)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;
        let attention_mask =
            Tensor::from_vec(attention_mask_flat, (batch_size, max_length), device)
                .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;
        let token_type_ids =
            Tensor::from_vec(token_type_ids_flat, (batch_size, max_length), device)
                .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        // Cast to i64 for embedding lookups (candle-core uses i64/u32 for indices).
        let input_ids_i64 = input_ids
            .to_dtype(candle_core::DType::U32)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;
        let token_type_ids_u32 = token_type_ids
            .to_dtype(candle_core::DType::U32)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        // BERT forward pass.
        let hidden_states = bert_forward(
            &input_ids_i64,
            &token_type_ids_u32,
            Some(&attention_mask),
            weights,
            config,
        )
        .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        // Mean pooling over non-padding tokens.
        let attention_mask_float = attention_mask
            .to_dtype(candle_core::DType::F32)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;
        let pooled = mean_pooling(&hidden_states, &attention_mask_float)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        // L2 normalization.
        let normalized = normalize_l2(&pooled)
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        // Extract each row as a Vec<f32> and construct Embedding value objects.
        let batch_vectors: Vec<Vec<f32>> = normalized
            .to_vec2::<f32>()
            .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))?;

        batch_vectors
            .into_iter()
            .map(|vector| {
                Embedding::new(vector)
                    .map_err(|error| EmbedderError::InferenceFailed(error.to_string()))
            })
            .collect()
    }

    /// Runs inference over `texts` in windows of [`EMBED_SUB_BATCH_SIZE`],
    /// delegating each window to `run_window` and concatenating the per-window
    /// results in order.
    ///
    /// The output is byte-for-byte identical to a single `run_window` call over
    /// all `texts` (each text is tokenized/padded independently, and windows do
    /// not interact), but `run_window` never sees more than
    /// `EMBED_SUB_BATCH_SIZE` texts at once, so the peak tensor never exceeds
    /// `(EMBED_SUB_BATCH_SIZE x MAX_SEQUENCE_LENGTH)`. Order is preserved:
    /// embedding `i` still maps to `texts[i]`.
    ///
    /// `run_window` is injected so the windowing/concat/order boundary is unit
    /// testable with a stub (no model, no 80 MB download); production wraps
    /// [`Self::run_batch_inference`].
    fn run_inference_sub_batched<F>(
        texts: &[&str],
        mut run_window: F,
    ) -> Result<Vec<Embedding>, EmbedderError>
    where
        F: FnMut(&[&str]) -> Result<Vec<Embedding>, EmbedderError>,
    {
        if texts.is_empty() {
            return Ok(vec![]);
        }

        let mut out = Vec::with_capacity(texts.len());
        for window in texts.chunks(EMBED_SUB_BATCH_SIZE) {
            out.extend(run_window(window)?);
        }
        Ok(out)
    }
}

#[async_trait]
impl Embedder for CandleEmbedder {
    /// Embeds a single text string into a 384-dimensional vector.
    ///
    /// CPU-bound inference runs in a `spawn_blocking` worker to avoid blocking the async executor.
    async fn embed(&self, text: &str) -> Result<Embedding, EmbedderError> {
        let weights = self.weights.clone();
        let tokenizer = self.tokenizer.clone();
        let config = self.config.clone();
        let device = self.device.clone();
        let text = text.to_owned();

        tokio::task::spawn_blocking(move || {
            Self::run_batch_inference(&weights, &tokenizer, &config, &device, &[text.as_str()])
                .and_then(|mut embeddings| {
                    embeddings.pop().ok_or_else(|| {
                        EmbedderError::InferenceFailed("empty result from batch inference".into())
                    })
                })
        })
        .await
        .map_err(|join_error| EmbedderError::InferenceFailed(join_error.to_string()))?
    }

    /// Embeds a batch of text strings, returning one 384-dimensional vector per input.
    ///
    /// Preferred over calling `embed` in a loop: all texts are processed in a single
    /// forward pass, significantly reducing overhead for N > 1 inputs.
    async fn embed_batch<'a>(&self, texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError> {
        if texts.is_empty() {
            return Ok(vec![]);
        }

        let weights = self.weights.clone();
        let tokenizer = self.tokenizer.clone();
        let config = self.config.clone();
        let device = self.device.clone();
        let owned_texts: Vec<String> = texts.iter().map(|text| (*text).to_owned()).collect();

        tokio::task::spawn_blocking(move || {
            let text_refs: Vec<&str> = owned_texts.iter().map(String::as_str).collect();
            Self::run_inference_sub_batched(&text_refs, |window| {
                Self::run_batch_inference(&weights, &tokenizer, &config, &device, window)
            })
        })
        .await
        .map_err(|join_error| EmbedderError::InferenceFailed(join_error.to_string()))?
    }
}

/// Null implementation of `Embedder` for `--no-embed` / `POLYDOCS_OFFLINE=1` mode.
///
/// Always returns `EmbedderError::Unavailable`, allowing the system to continue in
/// FTS5-only degraded mode. See infrastructure.md §7.3 and use-case.md §10.3.
pub struct NullEmbedder;

#[async_trait]
impl Embedder for NullEmbedder {
    async fn embed(&self, _text: &str) -> Result<Embedding, EmbedderError> {
        Err(EmbedderError::Unavailable)
    }

    async fn embed_batch<'a>(&self, _texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError> {
        Err(EmbedderError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn null_embedder_returns_unavailable_for_embed() {
        let embedder = NullEmbedder;
        let result = embedder.embed("hello world").await;
        assert!(matches!(result, Err(EmbedderError::Unavailable)));
    }

    #[tokio::test]
    async fn null_embedder_returns_unavailable_for_embed_batch() {
        let embedder = NullEmbedder;
        let result = embedder.embed_batch(&["hello", "world"]).await;
        assert!(matches!(result, Err(EmbedderError::Unavailable)));
    }

    #[tokio::test]
    async fn null_embedder_returns_unavailable_for_empty_batch() {
        let embedder = NullEmbedder;
        let result = embedder.embed_batch(&[]).await;
        assert!(matches!(result, Err(EmbedderError::Unavailable)));
    }

    /// Builds a 384-dim `Embedding` that encodes `value` in its first element so
    /// the input→output mapping can be decoded back in tests.
    fn encode_index_embedding(value: usize) -> Embedding {
        let mut vector = vec![0.0f32; Embedding::DIM];
        vector[0] = value as f32;
        Embedding::new(vector).expect("384-dim vector must be valid")
    }

    /// Drives the real `run_inference_sub_batched` across the 48/48/4 window
    /// boundary with a stub per-window closure (no model, no 80 MB download).
    ///
    /// The stub parses each window text as its index and returns an embedding
    /// encoding that index; the test then asserts:
    /// - count: 100 inputs → 100 embeddings,
    /// - order/concat: `out[i]` decodes back to input `i` across all windows,
    /// - windowing: no window exceeds `EMBED_SUB_BATCH_SIZE`, and the windows
    ///   observed are exactly `[48, 48, 4]` (proving non-multiple lengths
    ///   concatenate and nothing is dropped or reordered).
    ///
    /// This exercises `run_inference_sub_batched` itself, so a dropped window,
    /// reversed concat, mis-sized `EMBED_SUB_BATCH_SIZE`, or early return on
    /// non-empty input would fail the test.
    #[test]
    fn sub_batched_preserves_count_and_order() {
        let inputs: Vec<String> = (0..100).map(|index| index.to_string()).collect();
        let input_refs: Vec<&str> = inputs.iter().map(String::as_str).collect();

        let mut observed_window_sizes = Vec::new();
        let out = CandleEmbedder::run_inference_sub_batched(&input_refs, |window| {
            observed_window_sizes.push(window.len());
            assert!(
                window.len() <= EMBED_SUB_BATCH_SIZE,
                "no window may exceed EMBED_SUB_BATCH_SIZE"
            );
            assert!(!window.is_empty(), "windows must never be empty");
            Ok(window
                .iter()
                .map(|text| {
                    let index: usize = text.parse().expect("stub input must be a usize");
                    encode_index_embedding(index)
                })
                .collect())
        })
        .expect("sub-batched inference must succeed with a stub closure");

        // Count.
        assert_eq!(out.len(), 100, "100 inputs must yield 100 embeddings");

        // Order / concat: out[i] must decode back to input i across windows.
        for (index, embedding) in out.iter().enumerate() {
            assert_eq!(
                embedding.as_slice()[0] as usize,
                index,
                "embedding {index} must map back to input {index} (order preserved across windows)"
            );
        }

        // Windowing: 100 / 48 → [48, 48, 4], proving non-multiple concatenation.
        assert_eq!(observed_window_sizes, vec![48, 48, 4]);
    }

    /// Empty input must early-return `Ok(vec![])` and never invoke the closure.
    #[test]
    fn sub_batched_returns_empty_without_invoking_closure() {
        let mut invoked = false;
        let out = CandleEmbedder::run_inference_sub_batched(&[], |_window| {
            invoked = true;
            Ok(vec![])
        })
        .expect("empty input must succeed");

        assert!(out.is_empty(), "empty input must yield no embeddings");
        assert!(!invoked, "the closure must not run on empty input");
    }

    /// A window error must propagate (no silent drop / partial concat).
    #[test]
    fn sub_batched_propagates_window_error() {
        let inputs: Vec<String> = (0..50).map(|index| index.to_string()).collect();
        let input_refs: Vec<&str> = inputs.iter().map(String::as_str).collect();

        let mut window_count = 0;
        let result = CandleEmbedder::run_inference_sub_batched(&input_refs, |_window| {
            window_count += 1;
            // Fail on the SECOND window (the 49..50 tail), after the first
            // succeeds, to prove the error short-circuits the concat.
            if window_count == 2 {
                Err(EmbedderError::InferenceFailed("boom".to_string()))
            } else {
                Ok(vec![encode_index_embedding(0); EMBED_SUB_BATCH_SIZE])
            }
        });

        assert!(
            matches!(result, Err(EmbedderError::InferenceFailed(_))),
            "a window error must propagate, not be swallowed"
        );
    }

    #[test]
    fn candle_embedder_returns_model_not_found_when_model_file_is_missing() {
        let temporary_directory = tempfile::tempdir().expect("failed to create temp dir");
        let result = CandleEmbedder::new(temporary_directory.path());
        assert!(matches!(result, Err(EmbedderError::ModelNotFound { .. })));
    }

    #[test]
    fn candle_embedder_returns_model_not_found_when_tokenizer_is_missing() {
        let temporary_directory = tempfile::tempdir().expect("failed to create temp dir");
        // Create a fake model.safetensors but no tokenizer.json
        let model_path = temporary_directory.path().join(MODEL_FILE_NAME);
        std::fs::write(&model_path, b"fake").expect("failed to write fake model");
        let result = CandleEmbedder::new(temporary_directory.path());
        assert!(matches!(result, Err(EmbedderError::ModelNotFound { .. })));
    }

    #[test]
    fn candle_embedder_model_not_found_error_contains_path() {
        let temporary_directory = tempfile::tempdir().expect("failed to create temp dir");
        let result = CandleEmbedder::new(temporary_directory.path());
        match result {
            Err(EmbedderError::ModelNotFound { path }) => {
                assert!(!path.is_empty(), "path should not be empty");
            }
            Ok(_) => panic!("expected ModelNotFound but got Ok"),
            Err(other) => panic!("expected ModelNotFound but got Err({other})"),
        }
    }
}

#[cfg(test)]
mod proptest_tests {
    use polydocs_domain::domain::value_object::Embedding;
    use proptest::prelude::*;

    proptest! {
        /// TST-091: `Embedding::new` with dim ≠ 384 always returns `Err`.
        ///
        /// Verifies the DD-074 EmbeddingDimInvariantPolicy: only 384-dimensional
        /// vectors are accepted; all other sizes are rejected with a validation error.
        #[test]
        fn embedding_rejects_wrong_dim(
            dim in 0usize..1000usize
        ) {
            prop_assume!(dim != Embedding::DIM);
            let vector = vec![0.0f32; dim];
            let result = Embedding::new(vector);
            prop_assert!(result.is_err());
        }

        /// `Embedding::new` with exactly 384 elements always returns `Ok`.
        #[test]
        fn embedding_accepts_correct_dim(
            values in proptest::collection::vec(proptest::num::f32::ANY, 384..=384)
        ) {
            let result = Embedding::new(values);
            prop_assert!(result.is_ok());
        }
    }
}
