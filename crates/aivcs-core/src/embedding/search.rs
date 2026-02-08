use crate::error::{AivcsError, Result};
use crate::model::Entity;
use crate::storage::Storage;

use super::backend::EmbeddingBackend;

/// Result of a semantic search.
#[derive(Debug, Clone)]
pub struct SearchResult {
    pub entity: Entity,
    pub score: f32,
}

/// Brute-force cosine similarity search over entity embeddings.
///
/// For typical projects (<5K entities), this is sub-millisecond.
/// When benchmarks show slowdown (>10K entities), swap in `usearch`.
pub struct SemanticSearch<'a> {
    storage: &'a dyn Storage,
    backend: &'a dyn EmbeddingBackend,
}

impl<'a> SemanticSearch<'a> {
    pub fn new(storage: &'a dyn Storage, backend: &'a dyn EmbeddingBackend) -> Self {
        Self { storage, backend }
    }

    /// Search for entities semantically similar to the query text.
    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let query_embedding = self.backend.generate(query)?;
        self.search_by_vector(&query_embedding, limit).await
    }

    /// Search using a pre-computed query vector.
    pub async fn search_by_vector(
        &self,
        query_vec: &[f32],
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let expected_dim = self.backend.dimension();
        if query_vec.len() != expected_dim {
            return Err(AivcsError::EmbeddingDimension {
                expected: expected_dim,
                got: query_vec.len(),
            });
        }

        // Load all embeddings from storage
        let all_embeddings = self.storage.get_all_embeddings().await?;

        // Compute cosine similarity for each
        let mut scored: Vec<(String, f32)> = all_embeddings
            .into_iter()
            .filter_map(|(entity_id, embedding)| {
                let score = cosine_similarity(query_vec, &embedding);
                if score.is_finite() {
                    Some((entity_id, score))
                } else {
                    None
                }
            })
            .collect();

        // Sort by score descending
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(limit);

        // Fetch entities
        let mut results = Vec::with_capacity(scored.len());
        for (entity_id, score) in scored {
            if let Some(entity) = self.storage.get_entity(&entity_id).await? {
                results.push(SearchResult { entity, score });
            }
        }

        Ok(results)
    }

    /// Store or update an embedding for an entity.
    pub async fn store_embedding(&self, entity_id: &str, text: &str) -> Result<()> {
        let embedding = self.backend.generate(text)?;
        self.storage.upsert_embedding(entity_id, &embedding).await
    }

    /// Store embeddings for multiple entities at once (batch).
    pub async fn store_embeddings_batch(
        &self,
        items: &[(&str, &str)], // (entity_id, text)
    ) -> Result<()> {
        let texts: Vec<&str> = items.iter().map(|(_, t)| *t).collect();
        let embeddings = self.backend.generate_batch(&texts)?;

        for ((entity_id, _), embedding) in items.iter().zip(embeddings.iter()) {
            self.storage.upsert_embedding(entity_id, embedding).await?;
        }

        Ok(())
    }

    /// Delete an entity's embedding.
    pub async fn delete_embedding(&self, entity_id: &str) -> Result<bool> {
        self.storage.delete_embedding(entity_id).await
    }
}

/// Compute cosine similarity between two vectors.
fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }

    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }

    dot / (norm_a * norm_b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cosine_similarity_identical() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        let sim = cosine_similarity(&a, &b);
        assert!((sim - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_cosine_similarity_orthogonal() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0];
        let sim = cosine_similarity(&a, &b);
        assert!(sim.abs() < 1e-6);
    }

    #[test]
    fn test_cosine_similarity_opposite() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![-1.0, 0.0, 0.0];
        let sim = cosine_similarity(&a, &b);
        assert!((sim + 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_cosine_similarity_similar() {
        let a = vec![1.0, 1.0, 0.0];
        let b = vec![1.0, 0.9, 0.1];
        let sim = cosine_similarity(&a, &b);
        assert!(sim > 0.9); // Very similar
    }

    #[test]
    fn test_cosine_similarity_zero_vector() {
        let a = vec![0.0, 0.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        let sim = cosine_similarity(&a, &b);
        assert_eq!(sim, 0.0);
    }
}
