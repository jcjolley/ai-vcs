/**
 * Relationship storage operations
 */

import type { Storage } from './lance.js';
import type {
  Relationship,
  RelationshipInput,
  RelationshipType,
  RelationshipMetadata
} from '../types/index.js';

/**
 * Convert storage row to Relationship object
 */
function rowToRelationship(row: Record<string, unknown>): Relationship {
  return {
    from_id: row.from_id as string,
    to_id: row.to_id as string,
    type: row.type as RelationshipType,
    metadata: JSON.parse(row.metadata as string || '{}')
  };
}

/**
 * Convert Relationship to storage row
 */
function relationshipToRow(rel: Relationship): Record<string, unknown> {
  return {
    from_id: rel.from_id,
    to_id: rel.to_id,
    type: rel.type,
    metadata: JSON.stringify(rel.metadata)
  };
}

/**
 * Create a new relationship
 */
export async function createRelationship(
  storage: Storage,
  input: RelationshipInput
): Promise<Relationship> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  const relationship: Relationship = {
    from_id: input.from_id,
    to_id: input.to_id,
    type: input.type,
    metadata: input.metadata ?? {}
  };

  // Check for duplicate
  const existing = await getRelationship(
    storage,
    input.from_id,
    input.to_id,
    input.type
  );

  if (existing) {
    // Update metadata if relationship exists
    return updateRelationshipMetadata(
      storage,
      input.from_id,
      input.to_id,
      input.type,
      input.metadata ?? {}
    );
  }

  await table.add([relationshipToRow(relationship)]);

  return relationship;
}

/**
 * Get a specific relationship
 */
export async function getRelationship(
  storage: Storage,
  fromId: string,
  toId: string,
  type: RelationshipType
): Promise<Relationship | null> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  const results = await table
    .query()
    .where(`from_id = '${fromId}' AND to_id = '${toId}' AND type = '${type}'`)
    .limit(1)
    .toArray();

  if (results.length === 0) return null;

  return rowToRelationship(results[0]);
}

/**
 * Update relationship metadata
 */
export async function updateRelationshipMetadata(
  storage: Storage,
  fromId: string,
  toId: string,
  type: RelationshipType,
  metadata: RelationshipMetadata
): Promise<Relationship> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  const existing = await getRelationship(storage, fromId, toId, type);

  const relationship: Relationship = existing
    ? { ...existing, metadata: { ...existing.metadata, ...metadata } }
    : { from_id: fromId, to_id: toId, type, metadata };

  // Delete existing and re-add
  await table.delete(
    `from_id = '${fromId}' AND to_id = '${toId}' AND type = '${type}'`
  );
  await table.add([relationshipToRow(relationship)]);

  return relationship;
}

/**
 * Delete a relationship
 */
export async function deleteRelationship(
  storage: Storage,
  fromId: string,
  toId: string,
  type: RelationshipType
): Promise<boolean> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  const existing = await getRelationship(storage, fromId, toId, type);
  if (!existing) return false;

  await table.delete(
    `from_id = '${fromId}' AND to_id = '${toId}' AND type = '${type}'`
  );
  return true;
}

/**
 * Get all relationships from an entity/type
 */
export async function getOutgoingRelationships(
  storage: Storage,
  fromId: string,
  options: {
    type?: RelationshipType | RelationshipType[];
    limit?: number;
  } = {}
): Promise<Relationship[]> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  let whereClause = `from_id = '${fromId}'`;

  if (options.type) {
    const types = Array.isArray(options.type) ? options.type : [options.type];
    const typeCondition = types.map(t => `type = '${t}'`).join(' OR ');
    whereClause += ` AND (${typeCondition})`;
  }

  let query = table.query().where(whereClause);

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  return results.map(rowToRelationship);
}

/**
 * Get all relationships to an entity/type
 */
export async function getIncomingRelationships(
  storage: Storage,
  toId: string,
  options: {
    type?: RelationshipType | RelationshipType[];
    limit?: number;
  } = {}
): Promise<Relationship[]> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  let whereClause = `to_id = '${toId}'`;

  if (options.type) {
    const types = Array.isArray(options.type) ? options.type : [options.type];
    const typeCondition = types.map(t => `type = '${t}'`).join(' OR ');
    whereClause += ` AND (${typeCondition})`;
  }

  let query = table.query().where(whereClause);

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  return results.map(rowToRelationship);
}

/**
 * Delete all relationships for an entity
 */
export async function deleteEntityRelationships(
  storage: Storage,
  entityId: string
): Promise<number> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  // Count existing relationships
  const outgoing = await getOutgoingRelationships(storage, entityId);
  const incoming = await getIncomingRelationships(storage, entityId);
  const count = outgoing.length + incoming.length;

  // Delete both directions
  await table.delete(`from_id = '${entityId}'`);
  await table.delete(`to_id = '${entityId}'`);

  return count;
}

/**
 * Get entities that consume a type
 */
export async function getTypeConsumers(
  storage: Storage,
  typeId: string
): Promise<Relationship[]> {
  return getIncomingRelationships(storage, typeId, { type: 'consumes' });
}

/**
 * Get entities that produce a type
 */
export async function getTypeProducers(
  storage: Storage,
  typeId: string
): Promise<Relationship[]> {
  return getIncomingRelationships(storage, typeId, { type: 'produces' });
}

/**
 * Get callers of an entity
 */
export async function getCallers(
  storage: Storage,
  entityId: string
): Promise<Relationship[]> {
  return getIncomingRelationships(storage, entityId, { type: 'calls' });
}

/**
 * Get callees of an entity
 */
export async function getCallees(
  storage: Storage,
  entityId: string
): Promise<Relationship[]> {
  return getOutgoingRelationships(storage, entityId, { type: 'calls' });
}

/**
 * Get tests for an entity
 */
export async function getTests(
  storage: Storage,
  entityId: string
): Promise<Relationship[]> {
  return getIncomingRelationships(storage, entityId, { type: 'tested_by' });
}

/**
 * List all relationships with optional filters
 */
export async function listRelationships(
  storage: Storage,
  options: {
    type?: RelationshipType | RelationshipType[];
    limit?: number;
  } = {}
): Promise<Relationship[]> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  let query = table.query();

  if (options.type) {
    const types = Array.isArray(options.type) ? options.type : [options.type];
    const typeCondition = types.map(t => `type = '${t}'`).join(' OR ');
    query = query.where(typeCondition);
  }

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  return results.map(rowToRelationship);
}

/**
 * Bulk create relationships
 */
export async function createRelationships(
  storage: Storage,
  inputs: RelationshipInput[]
): Promise<Relationship[]> {
  const results: Relationship[] = [];

  for (const input of inputs) {
    const rel = await createRelationship(storage, input);
    results.push(rel);
  }

  return results;
}

/**
 * Replace all relationships of a specific type from an entity
 */
export async function replaceOutgoingRelationships(
  storage: Storage,
  fromId: string,
  type: RelationshipType,
  newRelationships: Array<{ to_id: string; metadata?: RelationshipMetadata }>
): Promise<Relationship[]> {
  const table = storage.tables.relationships;
  if (!table) throw new Error('Relationships table not initialized');

  // Delete existing
  await table.delete(`from_id = '${fromId}' AND type = '${type}'`);

  // Create new
  const results: Relationship[] = [];
  for (const rel of newRelationships) {
    const created = await createRelationship(storage, {
      from_id: fromId,
      to_id: rel.to_id,
      type,
      metadata: rel.metadata
    });
    results.push(created);
  }

  return results;
}
