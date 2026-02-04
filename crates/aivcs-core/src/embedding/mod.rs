mod backend;
mod search;
mod text;

pub use backend::EmbeddingBackend;
pub use search::{SemanticSearch, SearchResult};
pub use text::build_embedding_text;

#[cfg(feature = "onnx")]
mod onnx;
#[cfg(feature = "onnx")]
pub use onnx::OnnxEmbedding;

/// A mock embedding backend that generates deterministic vectors for testing.
/// Uses a simple hash-based approach to produce consistent embeddings.
pub struct MockEmbedding {
    dim: usize,
}

impl MockEmbedding {
    pub fn new(dim: usize) -> Self {
        Self { dim }
    }
}

impl EmbeddingBackend for MockEmbedding {
    fn generate(&self, text: &str) -> crate::error::Result<Vec<f32>> {
        // Simple deterministic embedding: hash text into floats
        let mut embedding = vec![0.0f32; self.dim];
        let bytes = text.as_bytes();
        for (i, slot) in embedding.iter_mut().enumerate() {
            // Mix bytes into each dimension
            let mut hash: u32 = 0;
            for (j, &b) in bytes.iter().enumerate() {
                hash = hash.wrapping_mul(31).wrapping_add(b as u32).wrapping_add(i as u32 + j as u32);
            }
            *slot = ((hash % 1000) as f32 / 1000.0) - 0.5;
        }
        // Normalize to unit vector
        let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in &mut embedding {
                *x /= norm;
            }
        }
        Ok(embedding)
    }

    fn generate_batch(&self, texts: &[&str]) -> crate::error::Result<Vec<Vec<f32>>> {
        texts.iter().map(|t| self.generate(t)).collect()
    }

    fn dimension(&self) -> usize {
        self.dim
    }
}
