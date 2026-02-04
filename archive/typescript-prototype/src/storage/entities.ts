/**
 * Entity storage operations
 */

import type { Storage } from './lance.js';
import type { Entity, EntityInput, EntityState } from '../types/index.js';
import { generateId, now } from '../utils/index.js';
import { ErrorCodes, type AIVCSError } from '../types/index.js';

/**
 * Convert storage row to Entity object
 */
function rowToEntity(row: Record<string, unknown>): Entity {
  return {
    id: row.id as string,
    name: row.name as string,
    kind: row.kind as Entity['kind'],
    parent_id: row.parent_id as string | null,
    source: row.source as string | null,
    state: row.state as EntityState,
    embedding: row.embedding as number[],
    version_ns: row.version_ns as string | null,
    previous_names: JSON.parse(row.previous_names as string || '[]'),
    file_path: row.file_path as string | null,
    created_at: row.created_at as number,
    modified_at: row.modified_at as number
  };
}

/**
 * Convert Entity to storage row
 */
function entityToRow(entity: Entity): Record<string, unknown> {
  return {
    id: entity.id,
    name: entity.name,
    kind: entity.kind,
    parent_id: entity.parent_id,
    source: entity.source,
    state: entity.state,
    embedding: entity.embedding,
    version_ns: entity.version_ns,
    previous_names: JSON.stringify(entity.previous_names),
    file_path: entity.file_path,
    created_at: entity.created_at,
    modified_at: entity.modified_at
  };
}

/**
 * Create a new entity
 */
export async function createEntity(
  storage: Storage,
  input: EntityInput
): Promise<Entity> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  const timestamp = now();

  const entity: Entity = {
    id: generateId('entity'),
    name: input.name,
    kind: input.kind,
    parent_id: input.parent_id ?? null,
    source: input.source ?? null,
    state: 'DEFINED',
    embedding: new Array(384).fill(0),  // Empty embedding, will be updated
    version_ns: input.version_ns ?? null,
    previous_names: [],
    file_path: input.file_path ?? null,
    created_at: timestamp,
    modified_at: timestamp
  };

  await table.add([entityToRow(entity)]);

  return entity;
}

/**
 * Get entity by ID
 */
export async function getEntityById(
  storage: Storage,
  id: string
): Promise<Entity | null> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  const results = await table
    .query()
    .where(`id = '${id}'`)
    .limit(1)
    .toArray();

  if (results.length === 0) return null;

  return rowToEntity(results[0]);
}

/**
 * Get entity by name
 */
export async function getEntityByName(
  storage: Storage,
  name: string
): Promise<Entity | null> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  const results = await table
    .query()
    .where(`name = '${name}'`)
    .limit(1)
    .toArray();

  if (results.length === 0) return null;

  return rowToEntity(results[0]);
}

/**
 * Update an entity
 */
export async function updateEntity(
  storage: Storage,
  id: string,
  updates: Partial<Omit<Entity, 'id' | 'created_at'>>
): Promise<Entity> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  const existing = await getEntityById(storage, id);
  if (!existing) {
    const error: AIVCSError = {
      code: ErrorCodes.ENTITY_NOT_FOUND,
      message: `Entity not found: ${id}`
    };
    throw error;
  }

  // Handle name changes - track in previous_names
  let previousNames = existing.previous_names;
  if (updates.name && updates.name !== existing.name) {
    previousNames = [...previousNames, existing.name];
  }

  const updated: Entity = {
    ...existing,
    ...updates,
    previous_names: updates.previous_names ?? previousNames,
    modified_at: now()
  };

  // LanceDB doesn't have true update - delete and re-add
  await table.delete(`id = '${id}'`);
  await table.add([entityToRow(updated)]);

  return updated;
}

/**
 * Delete an entity
 */
export async function deleteEntity(
  storage: Storage,
  id: string
): Promise<boolean> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  const existing = await getEntityById(storage, id);
  if (!existing) return false;

  await table.delete(`id = '${id}'`);
  return true;
}

/**
 * List entities with optional filters
 */
export async function listEntities(
  storage: Storage,
  options: {
    kind?: Entity['kind'];
    state?: EntityState;
    parent_id?: string | null;
    limit?: number;
    offset?: number;
  } = {}
): Promise<Entity[]> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  let query = table.query();

  // Build filter conditions
  const conditions: string[] = [];

  if (options.kind) {
    conditions.push(`kind = '${options.kind}'`);
  }

  if (options.state) {
    conditions.push(`state = '${options.state}'`);
  }

  if (options.parent_id !== undefined) {
    if (options.parent_id === null) {
      conditions.push('parent_id IS NULL');
    } else {
      conditions.push(`parent_id = '${options.parent_id}'`);
    }
  }

  if (conditions.length > 0) {
    query = query.where(conditions.join(' AND '));
  }

  if (options.limit) {
    query = query.limit(options.limit);
  }

  // Note: LanceDB doesn't support offset directly in query builder
  // For MVP, we handle pagination in memory if needed
  const results = await query.toArray();

  const entities = results.map(rowToEntity);

  if (options.offset) {
    return entities.slice(options.offset);
  }

  return entities;
}

/**
 * Semantic search for entities
 */
export async function searchEntities(
  storage: Storage,
  embedding: number[],
  options: {
    limit?: number;
    kind?: Entity['kind'];
    state?: EntityState;
  } = {}
): Promise<Array<Entity & { score: number }>> {
  const table = storage.tables.entities;
  if (!table) throw new Error('Entities table not initialized');

  let query = table.vectorSearch(embedding);

  if (options.limit) {
    query = query.limit(options.limit);
  }

  // Build filter for post-processing
  // LanceDB vector search has limited filter support
  const results = await query.toArray();

  let entities = results.map(row => ({
    ...rowToEntity(row),
    score: row._distance as number ?? 0
  }));

  // Apply filters
  if (options.kind) {
    entities = entities.filter(e => e.kind === options.kind);
  }

  if (options.state) {
    entities = entities.filter(e => e.state === options.state);
  }

  return entities;
}

/**
 * Update entity embedding
 */
export async function updateEntityEmbedding(
  storage: Storage,
  id: string,
  embedding: number[]
): Promise<void> {
  await updateEntity(storage, id, { embedding });
}

/**
 * Transition entity state
 */
export async function transitionEntityState(
  storage: Storage,
  id: string,
  newState: EntityState
): Promise<Entity> {
  const entity = await getEntityById(storage, id);
  if (!entity) {
    const error: AIVCSError = {
      code: ErrorCodes.ENTITY_NOT_FOUND,
      message: `Entity not found: ${id}`
    };
    throw error;
  }

  // Validate state transition
  const validTransitions: Record<EntityState, EntityState[]> = {
    'DEFINED': ['SPECIFIED', 'DEPRECATED'],
    'SPECIFIED': ['IMPLEMENTED', 'DEFINED', 'DEPRECATED'],
    'IMPLEMENTED': ['FAILING', 'DEPRECATED', 'SPECIFIED'],
    'FAILING': ['IMPLEMENTED', 'DEPRECATED'],
    'DEPRECATED': ['DEFINED']  // Un-deprecate goes back to DEFINED
  };

  if (!validTransitions[entity.state]?.includes(newState)) {
    const error: AIVCSError = {
      code: ErrorCodes.INVALID_STATE_TRANSITION,
      message: `Invalid state transition: ${entity.state} → ${newState}`
    };
    throw error;
  }

  return updateEntity(storage, id, { state: newState });
}

/**
 * Check if entity name exists
 */
export async function entityNameExists(
  storage: Storage,
  name: string
): Promise<boolean> {
  const entity = await getEntityByName(storage, name);
  return entity !== null;
}
