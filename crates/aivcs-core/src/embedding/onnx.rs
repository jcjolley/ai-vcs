use std::path::Path;

use crate::error::{AivcsError, Result};
use super::backend::EmbeddingBackend;

/// ONNX Runtime embedding backend using MiniLM-L6-v2.
///
/// Requires the `onnx` feature flag.
/// Model file must be provided (typically `all-MiniLM-L6-v2.onnx`).
pub struct OnnxEmbedding {
    session: ort::Session,
    tokenizer: tokenizers::Tokenizer,
    dimension: usize,
}

impl OnnxEmbedding {
    /// Create a new ONNX embedding backend.
    ///
    /// `model_path` - Path to the ONNX model file (e.g., `all-MiniLM-L6-v2.onnx`)
    /// `tokenizer_path` - Path to the tokenizer JSON file
    pub fn new(model_path: &Path, tokenizer_path: &Path, dimension: usize) -> Result<Self> {
        let session = ort::Session::builder()
            .map_err(|e| AivcsError::EmbeddingError(format!("session builder: {}", e)))?
            .with_intra_threads(1)
            .map_err(|e| AivcsError::EmbeddingError(format!("intra threads: {}", e)))?
            .commit_from_file(model_path)
            .map_err(|e| AivcsError::EmbeddingError(format!("load model: {}", e)))?;

        let tokenizer = tokenizers::Tokenizer::from_file(tokenizer_path)
            .map_err(|e| AivcsError::EmbeddingError(format!("load tokenizer: {}", e)))?;

        Ok(Self {
            session,
            tokenizer,
            dimension,
        })
    }

    fn encode_text(&self, text: &str) -> Result<(Vec<i64>, Vec<i64>)> {
        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(|e| AivcsError::EmbeddingError(format!("tokenize: {}", e)))?;

        let input_ids: Vec<i64> = encoding.get_ids().iter().map(|&id| id as i64).collect();
        let attention_mask: Vec<i64> = encoding
            .get_attention_mask()
            .iter()
            .map(|&m| m as i64)
            .collect();

        Ok((input_ids, attention_mask))
    }

    fn mean_pool(embeddings: &[f32], attention_mask: &[i64], seq_len: usize, dim: usize) -> Vec<f32> {
        let mut pooled = vec![0.0f32; dim];
        let mut count = 0.0f32;

        for i in 0..seq_len {
            if attention_mask[i] == 1 {
                for j in 0..dim {
                    pooled[j] += embeddings[i * dim + j];
                }
                count += 1.0;
            }
        }

        if count > 0.0 {
            for x in &mut pooled {
                *x /= count;
            }
        }

        // L2 normalize
        let norm: f32 = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in &mut pooled {
                *x /= norm;
            }
        }

        pooled
    }
}

impl EmbeddingBackend for OnnxEmbedding {
    fn generate(&self, text: &str) -> Result<Vec<f32>> {
        let (input_ids, attention_mask) = self.encode_text(text)?;
        let seq_len = input_ids.len();

        let input_ids_array =
            ndarray::Array2::from_shape_vec((1, seq_len), input_ids.clone())
                .map_err(|e| AivcsError::EmbeddingError(format!("shape: {}", e)))?;
        let attention_mask_array =
            ndarray::Array2::from_shape_vec((1, seq_len), attention_mask.clone())
                .map_err(|e| AivcsError::EmbeddingError(format!("shape: {}", e)))?;

        let outputs = self
            .session
            .run(ort::inputs![input_ids_array, attention_mask_array]
                .map_err(|e| AivcsError::EmbeddingError(format!("inputs: {}", e)))?)
            .map_err(|e| AivcsError::EmbeddingError(format!("run: {}", e)))?;

        let output_tensor = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| AivcsError::EmbeddingError(format!("extract: {}", e)))?;

        let flat: Vec<f32> = output_tensor.iter().cloned().collect();
        let pooled = Self::mean_pool(&flat, &attention_mask, seq_len, self.dimension);

        Ok(pooled)
    }

    fn generate_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        // For now, sequential. Could be optimized with batched ONNX inference.
        texts.iter().map(|t| self.generate(t)).collect()
    }

    fn dimension(&self) -> usize {
        self.dimension
    }
}
