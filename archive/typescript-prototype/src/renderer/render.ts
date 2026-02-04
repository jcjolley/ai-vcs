/**
 * File renderer
 *
 * Transforms entities into source files:
 * - Computes imports from relationships
 * - Orders entities within file
 * - Renders TypeScript source
 */

import type { Storage } from '../storage/lance.js';
import type { Entity, Relationship } from '../types/index.js';
import { writeFileSync, mkdirSync, existsSync } from 'fs';
import { dirname, join } from 'path';
import { getEntityById, listEntities } from '../storage/entities.js';
import { getOutgoingRelationships } from '../storage/relationships.js';
import {
  inferFilePath,
  inferModulePath,
  groupByFilePath,
  getImportPath,
  DEFAULT_CONFIG,
  type ProjectConfig
} from './path.js';

export interface RenderResult {
  path: string;
  content: string;
  entities: string[];  // Entity IDs included
}

export interface RenderOptions {
  /** Project configuration */
  config?: ProjectConfig;

  /** Base path for output */
  basePath?: string;

  /** Write files to disk */
  write?: boolean;
}

/**
 * Render entities to files
 */
export async function renderEntities(
  storage: Storage,
  entityIds: string[],
  options: RenderOptions = {}
): Promise<RenderResult[]> {
  const config = options.config ?? DEFAULT_CONFIG;
  const results: RenderResult[] = [];

  // Get entities
  const entities: Entity[] = [];
  for (const id of entityIds) {
    const entity = await getEntityById(storage, id);
    if (entity) {
      entities.push(entity);
    }
  }

  // Group by file path
  const byFile = groupByFilePath(entities, config);

  // Render each file
  for (const [filePath, fileEntities] of byFile) {
    // Get ALL entities for this file (not just the ones being rendered)
    const allForFile = await getEntitiesForFile(storage, filePath, config);

    // Merge with entities being rendered
    const merged = mergeEntities(allForFile, fileEntities);

    // Compute imports
    const imports = await computeImports(storage, merged, filePath, config);

    // Order entities
    const ordered = orderEntities(merged);

    // Render file
    const content = renderFile(ordered, imports, config);

    results.push({
      path: filePath,
      content,
      entities: merged.map(e => e.id)
    });

    // Write to disk if requested
    if (options.write && options.basePath) {
      const fullPath = join(options.basePath, filePath);
      const dir = dirname(fullPath);

      if (!existsSync(dir)) {
        mkdirSync(dir, { recursive: true });
      }

      writeFileSync(fullPath, content);
    }
  }

  return results;
}

/**
 * Get all entities that should be in a file
 */
async function getEntitiesForFile(
  storage: Storage,
  filePath: string,
  config: ProjectConfig
): Promise<Entity[]> {
  const allEntities = await listEntities(storage);

  return allEntities.filter(entity => {
    const entityPath = entity.kind === 'module'
      ? inferModulePath(entity, config)
      : inferFilePath(entity, config);
    return entityPath === filePath;
  });
}

/**
 * Merge entity lists, preferring updated versions
 */
function mergeEntities(existing: Entity[], updated: Entity[]): Entity[] {
  const byId = new Map<string, Entity>();

  for (const entity of existing) {
    byId.set(entity.id, entity);
  }

  for (const entity of updated) {
    byId.set(entity.id, entity);
  }

  return Array.from(byId.values());
}

/**
 * Compute imports for entities in a file
 */
async function computeImports(
  storage: Storage,
  entities: Entity[],
  filePath: string,
  config: ProjectConfig
): Promise<Map<string, string[]>> {
  const imports = new Map<string, string[]>();  // Path → names

  for (const entity of entities) {
    // Get consumes relationships
    const consumes = await getOutgoingRelationships(storage, entity.id, {
      type: ['consumes', 'imports']
    });

    for (const rel of consumes) {
      // Get the target entity
      const targetEntity = await getEntityById(storage, rel.to_id);
      if (!targetEntity) continue;

      const targetPath = targetEntity.kind === 'module'
        ? inferModulePath(targetEntity, config)
        : inferFilePath(targetEntity, config);

      // Skip if same file
      if (targetPath === filePath) continue;

      const importPath = getImportPath(filePath, targetPath);

      if (!imports.has(importPath)) {
        imports.set(importPath, []);
      }

      const names = imports.get(importPath)!;
      if (!names.includes(targetEntity.name.split('.').pop()!)) {
        names.push(targetEntity.name.split('.').pop()!);
      }
    }
  }

  return imports;
}

/**
 * Order entities within a file
 *
 * Order:
 * 1. Types before functions
 * 2. Classes before functions
 * 3. Exports before non-exports
 * 4. Alphabetical within category
 */
function orderEntities(entities: Entity[]): Entity[] {
  return [...entities].sort((a, b) => {
    // Types first
    const aIsType = a.kind === 'type';
    const bIsType = b.kind === 'type';
    if (aIsType && !bIsType) return -1;
    if (!aIsType && bIsType) return 1;

    // Classes before functions
    const aIsClass = a.kind === 'class';
    const bIsClass = b.kind === 'class';
    if (aIsClass && !bIsClass) return -1;
    if (!aIsClass && bIsClass) return 1;

    // Alphabetical
    return a.name.localeCompare(b.name);
  });
}

/**
 * Render a complete TypeScript file
 */
function renderFile(
  entities: Entity[],
  imports: Map<string, string[]>,
  config: ProjectConfig
): string {
  const lines: string[] = [];

  // Add imports
  const sortedImports = Array.from(imports.entries()).sort(([a], [b]) =>
    a.localeCompare(b)
  );

  for (const [path, names] of sortedImports) {
    if (names.length === 1) {
      lines.push(`import { ${names[0]} } from '${path}';`);
    } else {
      lines.push(`import { ${names.sort().join(', ')} } from '${path}';`);
    }
  }

  if (sortedImports.length > 0) {
    lines.push('');
  }

  // Add entities
  for (let i = 0; i < entities.length; i++) {
    const entity = entities[i];

    if (entity.source) {
      // Add export keyword if not present
      const source = entity.source.trim();
      if (!source.startsWith('export ')) {
        lines.push(`export ${source}`);
      } else {
        lines.push(source);
      }
    } else {
      // Generate placeholder
      lines.push(generatePlaceholder(entity));
    }

    // Add blank line between entities
    if (i < entities.length - 1) {
      lines.push('');
    }
  }

  // Ensure trailing newline
  lines.push('');

  return lines.join('\n');
}

/**
 * Generate placeholder for entity without source
 */
function generatePlaceholder(entity: Entity): string {
  switch (entity.kind) {
    case 'function':
      return `// TODO: Implement ${entity.name}\nexport function ${entity.name.split('.').pop()}() {\n  throw new Error('Not implemented');\n}`;

    case 'class':
      return `// TODO: Implement ${entity.name}\nexport class ${entity.name.split('.').pop()} {\n  // Not implemented\n}`;

    case 'type':
      return `// TODO: Define ${entity.name}\nexport type ${entity.name.split('.').pop()} = unknown;`;

    case 'module':
      return `// Module: ${entity.name}`;

    default:
      return `// TODO: ${entity.kind} ${entity.name}`;
  }
}

/**
 * Render a single entity to source string
 */
export function renderEntity(entity: Entity): string {
  if (entity.source) {
    return entity.source;
  }
  return generatePlaceholder(entity);
}

/**
 * Check if rendered content would differ from existing
 */
export function hasChanges(
  existingContent: string,
  newContent: string
): boolean {
  // Normalize line endings and whitespace
  const normalize = (s: string) =>
    s.replace(/\r\n/g, '\n').replace(/\s+$/gm, '').trim();

  return normalize(existingContent) !== normalize(newContent);
}
