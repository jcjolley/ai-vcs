/**
 * Parser exports for AI-VCS
 */

// TypeScript parser
export {
  parseTypeScript,
  getSyntaxTree,
  parseTypeString,
  type ParseResult,
  type ParsedEntity,
  type FunctionSignature,
  type ParameterInfo,
  type TypeDefinition,
  type ImportInfo,
  type ExportInfo
} from './typescript.js';

// Data flow extraction
export {
  extractDataFlow,
  extractCalls,
  mergeExtractionResults,
  type ExtractionResult
} from './extract.js';

// Embedding generation
export {
  generateEmbedding,
  generateEntityEmbedding,
  generateEmbeddings,
  cosineSimilarity,
  getEmbeddingDimension,
  createZeroEmbedding,
  isValidEmbedding,
  warmupEmbeddingModel
} from './embedding.js';
