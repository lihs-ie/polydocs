//! Opt-in real-model smoke test for `CandleEmbedder` (NOT in default CI).
//!
//! This is the ONLY test that constructs `CandleEmbedder::with_download`, which
//! downloads the ~80MB all-MiniLM-L6-v2 model. It is `#[ignore]`d so that
//! `cargo test --all` never pulls the model — mirroring the `#[ignore]`
//! asciidoctor-subprocess pattern in `adoc_parser_contract.rs`.
//!
//! Run manually with:
//!   cargo test -p polydocs-infrastructure --test candle_embedder_smoke -- --ignored

use polydocs_domain::{Embedder, Embedding};
use polydocs_infrastructure::embed::{CandleEmbedder, mini_lm_model_directory};

#[tokio::test]
#[ignore = "downloads ~80MB all-MiniLM model; run with --ignored / nightly only"]
async fn candle_embedder_end_to_end() {
    let embedder = CandleEmbedder::with_download(&mini_lm_model_directory())
        .await
        .expect("model must load (network + cache available)");

    let embedding = embedder
        .embed("polydocs provides local docs context to coding agents")
        .await
        .expect("inference must succeed");

    assert_eq!(
        embedding.as_slice().len(),
        Embedding::DIM,
        "all-MiniLM-L6-v2 produces 384-dim vectors"
    );

    // all-MiniLM-L6-v2 sentence embeddings are L2-normalized.
    let norm: f32 = embedding
        .as_slice()
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    assert!(
        (norm - 1.0).abs() < 1e-2,
        "embedding must be approximately unit-normalized, got norm {norm}"
    );
}
