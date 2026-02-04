/**
 * Embedding generation using local model
 *
 * Uses @xenova/transformers to run sentence-transformers/all-MiniLM-L6-v2
 * locally, producing 384-dimensional embeddings for semantic search.
 */

import { pipeline } from '@xenova/transformers';

// Singleton pipeline instance - using any since @xenova/transformers types are complex
// eslint-disable-next-line @typescript-eslint/no-explicit-any
let embeddingPipeline: any = null;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
let pipelinePromise: Promise<any> | null = null;

// Model configuration
const MODEL_NAME = 'Xenova/all-MiniLM-L6-v2';
const EMBEDDING_DIM = 384;

/**
 * Initialize the embedding pipeline
 * This is lazy-loaded on first use
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
async function getEmbeddingPipeline(): Promise<any> {
  if (embeddingPipeline) {
    return embeddingPipeline;
  }

  if (pipelinePromise) {
    return pipelinePromise;
  }

  pipelinePromise = pipeline('feature-extraction', MODEL_NAME, {
    // Use quantized model for faster loading
    quantized: true
  });

  embeddingPipeline = await pipelinePromise;
  return embeddingPipeline;
}

/**
 * Generate embedding for text
 */
export async function generateEmbedding(text: string): Promise<number[]> {
  const pipe = await getEmbeddingPipeline();

  // Generate embedding
  const output = await pipe(text, {
    pooling: 'mean',
    normalize: true
  });

  // Convert to array
  const embedding = Array.from(output.data as Float32Array);

  // Ensure correct dimension
  if (embedding.length !== EMBEDDING_DIM) {
    throw new Error(
      `Unexpected embedding dimension: ${embedding.length} (expected ${EMBEDDING_DIM})`
    );
  }

  return embedding;
}

/**
 * Generate embedding for an entity
 * Combines name, kind, acceptance criteria, and source summary
 */
export async function generateEntityEmbedding(
  entity: {
    name: string;
    kind: string;
    acceptanceCriteria?: string[];
    source?: string | null;
  }
): Promise<number[]> {
  const parts: string[] = [
    entity.name,
    entity.kind
  ];

  if (entity.acceptanceCriteria?.length) {
    parts.push(entity.acceptanceCriteria.join(' '));
  }

  if (entity.source) {
    parts.push(summarizeSource(entity.source, 200));
  }

  const input = parts.filter(Boolean).join('\n');
  return generateEmbedding(input);
}

/**
 * Summarize source code for embedding
 * Extracts first N characters, breaking at word boundary
 */
function summarizeSource(source: string, maxChars: number): string {
  if (!source) return '';
  if (source.length <= maxChars) return source;

  const truncated = source.slice(0, maxChars);
  const lastSpace = truncated.lastIndexOf(' ');

  if (lastSpace > maxChars * 0.5) {
    return truncated.slice(0, lastSpace) + '...';
  }

  return truncated + '...';
}

/**
 * Batch generate embeddings for multiple texts
 */
export async function generateEmbeddings(texts: string[]): Promise<number[][]> {
  const results: number[][] = [];

  for (const text of texts) {
    results.push(await generateEmbedding(text));
  }

  return results;
}

/**
 * Calculate cosine similarity between two embeddings
 */
export function cosineSimilarity(a: number[], b: number[]): number {
  if (a.length !== b.length) {
    throw new Error('Embeddings must have same dimension');
  }

  let dotProduct = 0;
  let normA = 0;
  let normB = 0;

  for (let i = 0; i < a.length; i++) {
    dotProduct += a[i] * b[i];
    normA += a[i] * a[i];
    normB += b[i] * b[i];
  }

  const magnitude = Math.sqrt(normA) * Math.sqrt(normB);
  if (magnitude === 0) return 0;

  return dotProduct / magnitude;
}

/**
 * Get the embedding dimension
 */
export function getEmbeddingDimension(): number {
  return EMBEDDING_DIM;
}

/**
 * Create a zero embedding (for initialization)
 */
export function createZeroEmbedding(): number[] {
  return new Array(EMBEDDING_DIM).fill(0);
}

/**
 * Check if an embedding is valid
 */
export function isValidEmbedding(embedding: number[]): boolean {
  if (!Array.isArray(embedding)) return false;
  if (embedding.length !== EMBEDDING_DIM) return false;

  // Check that it's not all zeros
  const hasNonZero = embedding.some(v => v !== 0);
  if (!hasNonZero) return false;

  // Check all values are finite numbers
  return embedding.every(v => typeof v === 'number' && isFinite(v));
}

/**
 * Warm up the embedding model by loading it
 * Call this at startup to avoid first-request latency
 */
export async function warmupEmbeddingModel(): Promise<void> {
  await getEmbeddingPipeline();
}
