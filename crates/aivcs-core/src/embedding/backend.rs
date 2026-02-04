use crate::error::Result;

/// Abstraction over embedding generation.
///
/// Implementations:
/// - `OnnxEmbedding` — local ONNX Runtime with MiniLM-L6-v2 (behind `onnx` feature)
/// - `MockEmbedding` — deterministic hash-based vectors for testing
///
/// Future: API-based backends (OpenAI, Anthropic, etc.)
pub trait EmbeddingBackend {
    /// Generate an embedding vector for a single text.
    fn generate(&self, text: &str) -> Result<Vec<f32>>;

    /// Generate embeddings for a batch of texts.
    /// Default implementation calls `generate` sequentially.
    fn generate_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        texts.iter().map(|t| self.generate(t)).collect()
    }

    /// Return the embedding dimension (e.g., 384 for MiniLM-L6-v2).
    fn dimension(&self) -> usize;
}
