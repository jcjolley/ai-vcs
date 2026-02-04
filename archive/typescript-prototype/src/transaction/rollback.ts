/**
 * Rollback - Transaction failure handling
 *
 * Reverts changes made during a failed transaction:
 * - Deletes newly created entities
 * - Restores original entity states
 * - Deletes created relationships
 * - Deletes created ADR
 */

import type { Storage } from '../storage/lance.js';
import type { TransactionContext, RelationshipKey } from './manager.js';
import { deleteEntity, updateEntity } from '../storage/entities.js';
import { deleteRelationship } from '../storage/relationships.js';
import { deleteADR } from '../storage/adrs.js';

export interface RollbackResult {
  success: boolean;
  reason?: string;
  deletedEntities: string[];
  restoredEntities: string[];
  deletedRelationships: RelationshipKey[];
  deletedADR: boolean;
  errors: string[];
}

/**
 * Rollback a transaction
 *
 * Reverts all changes made during the transaction
 */
export async function rollbackTransaction(
  storage: Storage,
  ctx: TransactionContext
): Promise<RollbackResult> {
  const result: RollbackResult = {
    success: true,
    deletedEntities: [],
    restoredEntities: [],
    deletedRelationships: [],
    deletedADR: false,
    errors: []
  };

  // 1. Delete created relationships (do this first to avoid foreign key issues)
  for (const relKey of ctx.createdRelationships) {
    try {
      await deleteRelationship(storage, relKey.from_id, relKey.to_id, relKey.type);
      result.deletedRelationships.push(relKey);
    } catch (err) {
      result.errors.push(`Failed to delete relationship ${relKey.from_id}->${relKey.to_id}: ${err}`);
      result.success = false;
    }
  }

  // 2. Delete created entities
  for (const entityId of ctx.createdEntities) {
    try {
      await deleteEntity(storage, entityId);
      result.deletedEntities.push(entityId);
    } catch (err) {
      result.errors.push(`Failed to delete entity ${entityId}: ${err}`);
      result.success = false;
    }
  }

  // 3. Restore original entity states
  for (const [entityId, original] of ctx.originalEntities) {
    try {
      await updateEntity(storage, entityId, {
        name: original.name,
        kind: original.kind,
        parent_id: original.parent_id,
        source: original.source,
        state: original.state,
        embedding: original.embedding,
        version_ns: original.version_ns,
        previous_names: original.previous_names,
        file_path: original.file_path
      });
      result.restoredEntities.push(entityId);
    } catch (err) {
      result.errors.push(`Failed to restore entity ${entityId}: ${err}`);
      result.success = false;
    }
  }

  // 4. Delete created ADR
  if (ctx.createdADR) {
    try {
      await deleteADR(storage, ctx.createdADR);
      result.deletedADR = true;
    } catch (err) {
      result.errors.push(`Failed to delete ADR ${ctx.createdADR}: ${err}`);
      result.success = false;
    }
  }

  return result;
}

/**
 * Partial rollback - only delete specified entities
 */
export async function partialRollback(
  storage: Storage,
  entityIds: string[]
): Promise<{
  success: boolean;
  deletedEntities: string[];
  errors: string[];
}> {
  const result = {
    success: true,
    deletedEntities: [] as string[],
    errors: [] as string[]
  };

  for (const entityId of entityIds) {
    try {
      await deleteEntity(storage, entityId);
      result.deletedEntities.push(entityId);
    } catch (err) {
      result.errors.push(`Failed to delete entity ${entityId}: ${err}`);
      result.success = false;
    }
  }

  return result;
}

/**
 * Create a savepoint for partial rollback
 */
export function createSavepoint(ctx: TransactionContext): TransactionContext {
  // Return a deep copy of the current context
  return {
    chain: { ...ctx.chain },
    createdEntities: [...ctx.createdEntities],
    createdRelationships: [...ctx.createdRelationships],
    createdADR: ctx.createdADR,
    originalEntities: new Map(ctx.originalEntities)
  };
}

/**
 * Check if two relationship keys are equal
 */
function relationshipKeyEquals(a: RelationshipKey, b: RelationshipKey): boolean {
  return a.from_id === b.from_id && a.to_id === b.to_id && a.type === b.type;
}

/**
 * Rollback to a savepoint
 */
export async function rollbackToSavepoint(
  storage: Storage,
  currentCtx: TransactionContext,
  savepoint: TransactionContext
): Promise<RollbackResult> {
  // Find entities created after savepoint
  const entitiesToDelete = currentCtx.createdEntities.filter(
    id => !savepoint.createdEntities.includes(id)
  );

  // Find relationships created after savepoint
  const relationshipsToDelete = currentCtx.createdRelationships.filter(
    rel => !savepoint.createdRelationships.some(s => relationshipKeyEquals(rel, s))
  );

  const result: RollbackResult = {
    success: true,
    deletedEntities: [],
    restoredEntities: [],
    deletedRelationships: [],
    deletedADR: false,
    errors: []
  };

  // Delete relationships first
  for (const relKey of relationshipsToDelete) {
    try {
      await deleteRelationship(storage, relKey.from_id, relKey.to_id, relKey.type);
      result.deletedRelationships.push(relKey);
    } catch (err) {
      result.errors.push(`Failed to delete relationship ${relKey.from_id}->${relKey.to_id}: ${err}`);
      result.success = false;
    }
  }

  // Delete entities
  for (const entityId of entitiesToDelete) {
    try {
      await deleteEntity(storage, entityId);
      result.deletedEntities.push(entityId);
    } catch (err) {
      result.errors.push(`Failed to delete entity ${entityId}: ${err}`);
      result.success = false;
    }
  }

  // Handle ADR if created after savepoint
  if (currentCtx.createdADR && !savepoint.createdADR) {
    try {
      await deleteADR(storage, currentCtx.createdADR);
      result.deletedADR = true;
    } catch (err) {
      result.errors.push(`Failed to delete ADR ${currentCtx.createdADR}: ${err}`);
      result.success = false;
    }
  }

  return result;
}
