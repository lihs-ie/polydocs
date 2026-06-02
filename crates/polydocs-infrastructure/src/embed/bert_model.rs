/// BERT model implementation for all-MiniLM-L6-v2 using candle-core.
///
/// Implements the full BERT forward pass using candle-core tensor operations.
/// No candle-nn or candle-transformers dependency; only candle-core 0.10.2.
///
/// The model produces 384-dimensional sentence embeddings via mean pooling
/// followed by L2 normalization.
///
/// References:
/// - infrastructure.md §8.4 CandleEmbedder (DD-118)
/// - system-design.md §4.3 (candle-core 0.10.2)
use candle_core::{DType, Device, Result as CandleResult, Tensor};
use std::collections::HashMap;

/// Configuration for all-MiniLM-L6-v2.
///
/// 6 layers, 12 heads, hidden_size=384, intermediate_size=1536.
#[allow(dead_code)]
pub struct BertConfig {
    pub vocab_size: usize,
    pub hidden_size: usize,
    pub num_hidden_layers: usize,
    pub num_attention_heads: usize,
    pub intermediate_size: usize,
    pub max_position_embeddings: usize,
    pub type_vocab_size: usize,
    pub layer_norm_epsilon: f64,
}

impl BertConfig {
    pub fn all_mini_lm_l6_v2() -> Self {
        Self {
            vocab_size: 30522,
            hidden_size: 384,
            num_hidden_layers: 6,
            num_attention_heads: 12,
            intermediate_size: 1536,
            max_position_embeddings: 512,
            type_vocab_size: 2,
            layer_norm_epsilon: 1e-12,
        }
    }
}

/// Weights container for the BERT model loaded from safetensors.
pub struct BertWeights {
    tensors: HashMap<String, Tensor>,
}

impl BertWeights {
    pub fn load(path: &std::path::Path, device: &Device) -> CandleResult<Self> {
        let tensors = candle_core::safetensors::load(path, device)?;
        Ok(Self { tensors })
    }

    fn get(&self, name: &str) -> CandleResult<&Tensor> {
        self.tensors
            .get(name)
            .ok_or_else(|| candle_core::Error::Msg(format!("weight not found: {name}")))
    }
}

/// Embedding table lookup for a batch of sequences.
///
/// `weight` has shape `(vocab_size, hidden_size)`.
/// `ids` has shape `(batch_size, seq_len)` with U32 dtype.
/// Returns a tensor with shape `(batch_size, seq_len, hidden_size)`.
fn embed_lookup(weight: &Tensor, ids: &Tensor) -> CandleResult<Tensor> {
    let (batch_size, seq_len) = ids.dims2()?;
    let hidden_size = weight.dim(1)?;

    // Flatten to 1D for index_select, then reshape back.
    let flat_ids = ids.flatten_all()?;
    let flat_embeddings = weight.embedding(&flat_ids)?;
    flat_embeddings.reshape((batch_size, seq_len, hidden_size))
}

/// Layer normalization: `(x - mean) / sqrt(var + eps) * weight + bias`.
fn layer_norm(
    input: &Tensor,
    weight: &Tensor,
    bias: &Tensor,
    epsilon: f64,
) -> CandleResult<Tensor> {
    let mean = input.mean_keepdim(candle_core::D::Minus1)?;
    let deviation = input.broadcast_sub(&mean)?;
    let variance = deviation.sqr()?.mean_keepdim(candle_core::D::Minus1)?;
    let normalized = deviation.broadcast_div(&(variance + epsilon)?.sqrt()?)?;
    normalized.broadcast_mul(weight)?.broadcast_add(bias)
}

/// Numerically-stable softmax over the last dimension.
///
/// softmax(x)_i = exp(x_i - max(x)) / sum_j exp(x_j - max(x))
fn softmax_last_dim(input: &Tensor) -> CandleResult<Tensor> {
    let maximum = input.max_keepdim(candle_core::D::Minus1)?;
    let shifted = input.broadcast_sub(&maximum)?;
    let exponential = shifted.exp()?;
    let sum = exponential.sum_keepdim(candle_core::D::Minus1)?;
    exponential.broadcast_div(&sum)
}

/// Runs the BERT embeddings layer (token + position + token_type + LayerNorm).
fn bert_embeddings(
    input_ids: &Tensor,
    token_type_ids: &Tensor,
    weights: &BertWeights,
    config: &BertConfig,
) -> CandleResult<Tensor> {
    let sequence_length = input_ids.dim(1)?;

    // Token embeddings: (batch, seq_len, hidden_size)
    let word_embeddings_weight = weights.get("embeddings.word_embeddings.weight")?;
    let token_embeddings = embed_lookup(word_embeddings_weight, input_ids)?;

    // Position embeddings: sequential positions 0..sequence_length
    let position_ids: Vec<u32> = (0u32..sequence_length as u32).collect();
    let position_ids_tensor = Tensor::from_vec(position_ids, sequence_length, input_ids.device())?;
    let position_embeddings_weight = weights.get("embeddings.position_embeddings.weight")?;
    let position_embeddings_flat = position_embeddings_weight.embedding(&position_ids_tensor)?;
    // Add batch dimension: (1, seq_len, hidden_size)
    let position_embeddings = position_embeddings_flat.unsqueeze(0)?;

    // Token type embeddings: (batch, seq_len, hidden_size)
    let token_type_embeddings_weight = weights.get("embeddings.token_type_embeddings.weight")?;
    let token_type_embeddings = embed_lookup(token_type_embeddings_weight, token_type_ids)?;

    // Sum all embeddings
    let combined = token_embeddings
        .broadcast_add(&position_embeddings)?
        .add(&token_type_embeddings)?;

    // Layer normalization
    let ln_weight = weights.get("embeddings.LayerNorm.weight")?;
    let ln_bias = weights.get("embeddings.LayerNorm.bias")?;
    layer_norm(&combined, ln_weight, ln_bias, config.layer_norm_epsilon)
}

/// Runs a single BERT self-attention layer.
fn bert_self_attention(
    hidden_states: &Tensor,
    attention_mask: Option<&Tensor>,
    layer_index: usize,
    weights: &BertWeights,
    config: &BertConfig,
) -> CandleResult<Tensor> {
    let prefix = format!("encoder.layer.{layer_index}.attention.self");
    let head_size = config.hidden_size / config.num_attention_heads;

    // Q, K, V projections: linear(x, W, b) = x @ W.T + b
    let query_weight = weights.get(&format!("{prefix}.query.weight"))?;
    let query_bias = weights.get(&format!("{prefix}.query.bias"))?;
    let key_weight = weights.get(&format!("{prefix}.key.weight"))?;
    let key_bias = weights.get(&format!("{prefix}.key.bias"))?;
    let value_weight = weights.get(&format!("{prefix}.value.weight"))?;
    let value_bias = weights.get(&format!("{prefix}.value.bias"))?;

    let query = hidden_states
        .broadcast_matmul(&query_weight.t()?)?
        .broadcast_add(query_bias)?;
    let key = hidden_states
        .broadcast_matmul(&key_weight.t()?)?
        .broadcast_add(key_bias)?;
    let value = hidden_states
        .broadcast_matmul(&value_weight.t()?)?
        .broadcast_add(value_bias)?;

    // Reshape to (batch, num_heads, seq_len, head_size)
    let (batch_size, sequence_length, _) = hidden_states.dims3()?;
    let num_heads = config.num_attention_heads;

    let query = query
        .reshape((batch_size, sequence_length, num_heads, head_size))?
        .transpose(1, 2)?
        .contiguous()?;
    let key = key
        .reshape((batch_size, sequence_length, num_heads, head_size))?
        .transpose(1, 2)?
        .contiguous()?;
    let value = value
        .reshape((batch_size, sequence_length, num_heads, head_size))?
        .transpose(1, 2)?
        .contiguous()?;

    // Scaled dot-product attention scores: (batch, num_heads, seq_len, seq_len)
    let scale = (head_size as f64).sqrt();
    let attention_scores = query
        .broadcast_matmul(&key.transpose(2, 3)?)?
        .affine(1.0 / scale, 0.0)?;

    let attention_scores = if let Some(mask) = attention_mask {
        attention_scores.broadcast_add(mask)?
    } else {
        attention_scores
    };

    let attention_weights = softmax_last_dim(&attention_scores)?;

    // Weighted sum over values: (batch, num_heads, seq_len, head_size)
    let context = attention_weights
        .broadcast_matmul(&value)?
        .transpose(1, 2)?
        .contiguous()?
        .reshape((batch_size, sequence_length, config.hidden_size))?;

    Ok(context)
}

/// Runs the attention output projection + LayerNorm with residual.
fn bert_attention_output(
    attention_output: &Tensor,
    residual: &Tensor,
    layer_index: usize,
    weights: &BertWeights,
    config: &BertConfig,
) -> CandleResult<Tensor> {
    let prefix = format!("encoder.layer.{layer_index}.attention.output");

    let dense_weight = weights.get(&format!("{prefix}.dense.weight"))?;
    let dense_bias = weights.get(&format!("{prefix}.dense.bias"))?;
    let ln_weight = weights.get(&format!("{prefix}.LayerNorm.weight"))?;
    let ln_bias = weights.get(&format!("{prefix}.LayerNorm.bias"))?;

    let projected = attention_output
        .broadcast_matmul(&dense_weight.t()?)?
        .broadcast_add(dense_bias)?;
    let with_residual = projected.add(residual)?;
    layer_norm(
        &with_residual,
        ln_weight,
        ln_bias,
        config.layer_norm_epsilon,
    )
}

/// Runs the BERT intermediate (FFN first half): dense + GELU.
fn bert_intermediate(
    hidden_states: &Tensor,
    layer_index: usize,
    weights: &BertWeights,
) -> CandleResult<Tensor> {
    let prefix = format!("encoder.layer.{layer_index}.intermediate.dense");
    let weight = weights.get(&format!("{prefix}.weight"))?;
    let bias = weights.get(&format!("{prefix}.bias"))?;
    hidden_states
        .broadcast_matmul(&weight.t()?)?
        .broadcast_add(bias)?
        .gelu_erf()
}

/// Runs the BERT output (FFN second half): dense projection + LayerNorm with residual.
fn bert_output(
    intermediate: &Tensor,
    attention_output: &Tensor,
    layer_index: usize,
    weights: &BertWeights,
    config: &BertConfig,
) -> CandleResult<Tensor> {
    let prefix = format!("encoder.layer.{layer_index}.output");
    let dense_weight = weights.get(&format!("{prefix}.dense.weight"))?;
    let dense_bias = weights.get(&format!("{prefix}.dense.bias"))?;
    let ln_weight = weights.get(&format!("{prefix}.LayerNorm.weight"))?;
    let ln_bias = weights.get(&format!("{prefix}.LayerNorm.bias"))?;

    let projected = intermediate
        .broadcast_matmul(&dense_weight.t()?)?
        .broadcast_add(dense_bias)?;
    let with_residual = projected.add(attention_output)?;
    layer_norm(
        &with_residual,
        ln_weight,
        ln_bias,
        config.layer_norm_epsilon,
    )
}

/// Runs one full BERT encoder layer (self-attention + FFN).
fn bert_encoder_layer(
    hidden_states: &Tensor,
    attention_mask: Option<&Tensor>,
    layer_index: usize,
    weights: &BertWeights,
    config: &BertConfig,
) -> CandleResult<Tensor> {
    let self_attention_output =
        bert_self_attention(hidden_states, attention_mask, layer_index, weights, config)?;
    let attention_output = bert_attention_output(
        &self_attention_output,
        hidden_states,
        layer_index,
        weights,
        config,
    )?;
    let intermediate = bert_intermediate(&attention_output, layer_index, weights)?;
    bert_output(
        &intermediate,
        &attention_output,
        layer_index,
        weights,
        config,
    )
}

/// BERT model forward pass.
///
/// `input_ids`, `token_type_ids`: `(batch_size, seq_len)` tensors with U32 dtype.
/// `attention_mask`: optional `(batch_size, seq_len)` mask with F32 dtype (1=real, 0=padding).
///
/// Returns last-layer hidden states with shape `(batch, seq_len, hidden_size)`.
pub fn bert_forward(
    input_ids: &Tensor,
    token_type_ids: &Tensor,
    attention_mask: Option<&Tensor>,
    weights: &BertWeights,
    config: &BertConfig,
) -> CandleResult<Tensor> {
    // Convert F32 attention mask to additive mask: 0 for real tokens, -10000 for padding.
    // Shape: (batch, 1, 1, seq_len) for broadcasting with (batch, heads, seq, seq).
    let additive_mask = attention_mask
        .map(|mask| -> CandleResult<Tensor> {
            let float_mask = mask.to_dtype(DType::F32)?;
            let ones = float_mask.ones_like()?;
            let inverted = ones.sub(&float_mask)?;
            inverted.affine(-10000.0, 0.0)?.unsqueeze(1)?.unsqueeze(2)
        })
        .transpose()?;

    let mut hidden_states = bert_embeddings(input_ids, token_type_ids, weights, config)?;

    for layer_index in 0..config.num_hidden_layers {
        hidden_states = bert_encoder_layer(
            &hidden_states,
            additive_mask.as_ref(),
            layer_index,
            weights,
            config,
        )?;
    }

    Ok(hidden_states)
}

/// Mean pooling over the sequence dimension, weighted by the attention mask.
///
/// For each batch item, averages all non-padding token representations.
/// `hidden_states`: `(batch, seq_len, hidden_size)` with F32 dtype.
/// `attention_mask`: `(batch, seq_len)` with F32 dtype.
pub fn mean_pooling(hidden_states: &Tensor, attention_mask: &Tensor) -> CandleResult<Tensor> {
    // Expand mask to (batch, seq_len, hidden_size) for element-wise multiplication.
    let mask_expanded = attention_mask.unsqueeze(candle_core::D::Minus1)?;
    let masked = hidden_states.broadcast_mul(&mask_expanded)?;
    let sum = masked.sum(1)?;
    let count = mask_expanded.sum(1)?.clamp(1e-9_f64, f64::MAX)?;
    sum.broadcast_div(&count)
}

/// L2-normalizes each row of the embedding matrix.
///
/// `embeddings`: `(batch, hidden_size)`.
/// Returns `(batch, hidden_size)` with unit-norm rows.
pub fn normalize_l2(embeddings: &Tensor) -> CandleResult<Tensor> {
    let norm = embeddings
        .sqr()?
        .sum_keepdim(candle_core::D::Minus1)?
        .sqrt()?
        .clamp(1e-12_f64, f64::MAX)?;
    embeddings.broadcast_div(&norm)
}
