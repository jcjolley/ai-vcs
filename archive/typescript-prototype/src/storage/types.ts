/**
 * Type node storage operations
 */

import type { Storage } from './lance.js';
import type { TypeNode, TypeNodeInput, TypeKind } from '../types/index.js';
import { now } from '../utils/index.js';
import { PRIMITIVE_TYPES, isPrimitiveType } from '../types/index.js';

/**
 * Convert storage row to TypeNode object
 */
function rowToTypeNode(row: Record<string, unknown>): TypeNode {
  return {
    id: row.id as string,
    kind: row.kind as TypeKind,
    language: row.language as string | null,
    defined_by: row.defined_by as string | null,
    package: row.package as string | null,
    version: row.version as string | null,
    created_at: row.created_at as number
  };
}

/**
 * Convert TypeNode to storage row
 */
function typeNodeToRow(typeNode: TypeNode): Record<string, unknown> {
  return {
    id: typeNode.id,
    kind: typeNode.kind,
    language: typeNode.language,
    defined_by: typeNode.defined_by,
    package: typeNode.package,
    version: typeNode.version,
    created_at: typeNode.created_at
  };
}

/**
 * Create a new type node
 */
export async function createTypeNode(
  storage: Storage,
  input: TypeNodeInput
): Promise<TypeNode> {
  const table = storage.tables.types;
  if (!table) throw new Error('Types table not initialized');

  // Check if type already exists
  const existing = await getTypeNodeById(storage, input.id);
  if (existing) {
    return existing;  // Idempotent - return existing type
  }

  const typeNode: TypeNode = {
    id: input.id,
    kind: input.kind,
    language: input.language ?? null,
    defined_by: input.defined_by ?? null,
    package: input.package ?? null,
    version: input.version ?? null,
    created_at: now()
  };

  await table.add([typeNodeToRow(typeNode)]);

  return typeNode;
}

/**
 * Get type node by ID
 */
export async function getTypeNodeById(
  storage: Storage,
  id: string
): Promise<TypeNode | null> {
  const table = storage.tables.types;
  if (!table) throw new Error('Types table not initialized');

  const results = await table
    .query()
    .where(`id = '${id}'`)
    .limit(1)
    .toArray();

  if (results.length === 0) return null;

  return rowToTypeNode(results[0]);
}

/**
 * Get or create a type node
 * This is the primary way to reference types - creates if doesn't exist
 */
export async function getOrCreateTypeNode(
  storage: Storage,
  input: TypeNodeInput
): Promise<TypeNode> {
  const existing = await getTypeNodeById(storage, input.id);
  if (existing) return existing;

  return createTypeNode(storage, input);
}

/**
 * Update a type node
 */
export async function updateTypeNode(
  storage: Storage,
  id: string,
  updates: Partial<Omit<TypeNode, 'id' | 'created_at'>>
): Promise<TypeNode | null> {
  const table = storage.tables.types;
  if (!table) throw new Error('Types table not initialized');

  const existing = await getTypeNodeById(storage, id);
  if (!existing) return null;

  const updated: TypeNode = {
    ...existing,
    ...updates
  };

  await table.delete(`id = '${id}'`);
  await table.add([typeNodeToRow(updated)]);

  return updated;
}

/**
 * Delete a type node
 */
export async function deleteTypeNode(
  storage: Storage,
  id: string
): Promise<boolean> {
  const table = storage.tables.types;
  if (!table) throw new Error('Types table not initialized');

  const existing = await getTypeNodeById(storage, id);
  if (!existing) return false;

  await table.delete(`id = '${id}'`);
  return true;
}

/**
 * List type nodes with optional filters
 */
export async function listTypeNodes(
  storage: Storage,
  options: {
    kind?: TypeKind;
    language?: string;
    defined_by?: string;
    package?: string;
    limit?: number;
  } = {}
): Promise<TypeNode[]> {
  const table = storage.tables.types;
  if (!table) throw new Error('Types table not initialized');

  let query = table.query();

  const conditions: string[] = [];

  if (options.kind) {
    conditions.push(`kind = '${options.kind}'`);
  }

  if (options.language) {
    conditions.push(`language = '${options.language}'`);
  }

  if (options.defined_by) {
    conditions.push(`defined_by = '${options.defined_by}'`);
  }

  if (options.package) {
    conditions.push(`package = '${options.package}'`);
  }

  if (conditions.length > 0) {
    query = query.where(conditions.join(' AND '));
  }

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  return results.map(rowToTypeNode);
}

/**
 * Get types defined by an entity
 */
export async function getTypesByEntity(
  storage: Storage,
  entityId: string
): Promise<TypeNode[]> {
  return listTypeNodes(storage, { defined_by: entityId });
}

/**
 * Ensure primitive types exist in storage
 */
export async function ensurePrimitiveTypes(storage: Storage): Promise<void> {
  for (const primitiveId of PRIMITIVE_TYPES) {
    await getOrCreateTypeNode(storage, {
      id: primitiveId,
      kind: 'primitive',
      language: null
    });
  }
}

/**
 * Resolve a type ID to its definition
 * For primitives, returns the primitive type
 * For defined types, looks up the defining entity
 */
export async function resolveType(
  storage: Storage,
  typeId: string
): Promise<{
  type: TypeNode;
  definingEntity: string | null;
} | null> {
  const typeNode = await getTypeNodeById(storage, typeId);
  if (!typeNode) return null;

  return {
    type: typeNode,
    definingEntity: typeNode.defined_by
  };
}

/**
 * Find types by partial ID match (for search)
 */
export async function searchTypes(
  storage: Storage,
  query: string,
  options: { limit?: number } = {}
): Promise<TypeNode[]> {
  const table = storage.tables.types;
  if (!table) throw new Error('Types table not initialized');

  // LanceDB doesn't support LIKE queries directly
  // Get all types and filter in memory for MVP
  const allTypes = await listTypeNodes(storage, { limit: 1000 });

  const lowercaseQuery = query.toLowerCase();
  const matches = allTypes.filter(t =>
    t.id.toLowerCase().includes(lowercaseQuery)
  );

  return matches.slice(0, options.limit ?? 20);
}
