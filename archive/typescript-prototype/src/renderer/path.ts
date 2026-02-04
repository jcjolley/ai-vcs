/**
 * File path inference
 *
 * Infers file paths from entity names following conventions:
 * - name.parts → src/path/to/entity.ts
 * - Explicit file_path overrides convention
 */

import type { Entity } from '../types/index.js';

export interface ProjectConfig {
  /** Source root directory (default: "src") */
  sourceRoot: string;

  /** Language (MVP: TypeScript only) */
  language: 'typescript';

  /** File extension (default: ".ts") */
  fileExtension: string;
}

export const DEFAULT_CONFIG: ProjectConfig = {
  sourceRoot: 'src',
  language: 'typescript',
  fileExtension: '.ts'
};

/**
 * Infer file path from entity name
 *
 * Convention: name.parts → src/path/to/entity.ts
 *
 * @example
 * "auth.login" → "src/auth/login.ts"
 * "auth.middleware.rateLimit" → "src/auth/middleware/rateLimit.ts"
 */
export function inferFilePath(
  entity: Entity,
  config: ProjectConfig = DEFAULT_CONFIG
): string {
  // Explicit override always wins
  if (entity.file_path) {
    return entity.file_path;
  }

  const parts = entity.name.split('.');
  const entityName = parts.pop()!;
  const modulePath = parts.join('/');

  const srcDir = config.sourceRoot;
  const ext = config.fileExtension;

  if (modulePath) {
    return `${srcDir}/${modulePath}/${entityName}${ext}`;
  } else {
    return `${srcDir}/${entityName}${ext}`;
  }
}

/**
 * Infer file path for a module entity (uses index.ts)
 *
 * @example
 * "auth" module → "src/auth/index.ts"
 * "auth.middleware" module → "src/auth/middleware/index.ts"
 */
export function inferModulePath(
  entity: Entity,
  config: ProjectConfig = DEFAULT_CONFIG
): string {
  if (entity.kind !== 'module') {
    return inferFilePath(entity, config);
  }

  // Explicit override
  if (entity.file_path) {
    return entity.file_path;
  }

  const srcDir = config.sourceRoot;
  const modulePath = entity.name.replace(/\./g, '/');

  return `${srcDir}/${modulePath}/index.ts`;
}

/**
 * Group entities by their file path
 */
export function groupByFilePath(
  entities: Entity[],
  config: ProjectConfig = DEFAULT_CONFIG
): Map<string, Entity[]> {
  const groups = new Map<string, Entity[]>();

  for (const entity of entities) {
    const path = entity.kind === 'module'
      ? inferModulePath(entity, config)
      : inferFilePath(entity, config);

    if (!groups.has(path)) {
      groups.set(path, []);
    }
    groups.get(path)!.push(entity);
  }

  return groups;
}

/**
 * Get the import path from one file to another
 *
 * @example
 * from: "src/auth/login.ts", to: "src/auth/types.ts" → "./types"
 * from: "src/api/routes.ts", to: "src/auth/login.ts" → "../auth/login"
 */
export function getImportPath(
  fromFile: string,
  toFile: string
): string {
  // Remove file extensions
  const from = fromFile.replace(/\.tsx?$/, '');
  const to = toFile.replace(/\.tsx?$/, '');

  // Split into parts
  const fromParts = from.split('/');
  const toParts = to.split('/');

  // Remove filename from 'from' to get directory
  fromParts.pop();

  // Find common prefix
  let commonLength = 0;
  while (
    commonLength < fromParts.length &&
    commonLength < toParts.length &&
    fromParts[commonLength] === toParts[commonLength]
  ) {
    commonLength++;
  }

  // Build relative path
  const upCount = fromParts.length - commonLength;
  const upPath = upCount > 0 ? '../'.repeat(upCount) : './';
  const downPath = toParts.slice(commonLength).join('/');

  return upPath + downPath;
}

/**
 * Infer entity name from file path
 *
 * @example
 * "src/auth/login.ts" → "auth.login"
 * "src/auth/middleware/rateLimit.ts" → "auth.middleware.rateLimit"
 */
export function inferEntityName(
  filePath: string,
  config: ProjectConfig = DEFAULT_CONFIG
): string {
  let path = filePath;

  // Remove source root
  if (path.startsWith(config.sourceRoot + '/')) {
    path = path.slice(config.sourceRoot.length + 1);
  }

  // Remove extension
  path = path.replace(/\.tsx?$/, '');

  // Handle index files
  if (path.endsWith('/index')) {
    path = path.slice(0, -6);
  }

  // Convert slashes to dots
  return path.replace(/\//g, '.');
}

/**
 * Check if a file path is valid for the project
 */
export function isValidFilePath(
  filePath: string,
  config: ProjectConfig = DEFAULT_CONFIG
): boolean {
  // Must start with source root
  if (!filePath.startsWith(config.sourceRoot)) {
    return false;
  }

  // Must have correct extension
  if (!filePath.endsWith(config.fileExtension)) {
    return false;
  }

  // No double slashes
  if (filePath.includes('//')) {
    return false;
  }

  return true;
}

/**
 * Normalize a file path
 */
export function normalizeFilePath(filePath: string): string {
  return filePath
    .replace(/\\/g, '/')  // Windows paths
    .replace(/\/+/g, '/')  // Multiple slashes
    .replace(/^\.\//, ''); // Leading ./
}
