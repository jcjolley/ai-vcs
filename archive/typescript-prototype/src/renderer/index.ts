/**
 * Renderer exports for AI-VCS
 */

// Path inference
export {
  inferFilePath,
  inferModulePath,
  groupByFilePath,
  getImportPath,
  inferEntityName,
  isValidFilePath,
  normalizeFilePath,
  DEFAULT_CONFIG,
  type ProjectConfig
} from './path.js';

// File rendering
export {
  renderEntities,
  renderEntity,
  hasChanges,
  type RenderResult,
  type RenderOptions
} from './render.js';
