/**
 * Transaction Manager
 *
 * Orchestrates the commit pipeline:
 * DEFINE → SPECIFY → IMPLEMENT → COMMITTED
 *
 * Handles:
 * - Transaction lifecycle
 * - State transitions
 * - Rollback on failure
 */

import type { Storage } from '../storage/lance.js';
import type { Chain, ChainType, ChainPhase } from '../types/index.js';
import type { ADRInput, Entity, EntityInput, Relationship } from '../types/index.js';
import { ErrorCodes, type AIVCSError } from '../types/index.js';
import {
  createChain,
  getChainById,
  updateChain,
  transitionChainPhase,
  addEntityToChain,
  setChainADR,
  commitChain,
  abandonChain,
  checkChainConflicts
} from '../storage/chains.js';
import {
  createEntity,
  getEntityByName,
  updateEntity,
  deleteEntity
} from '../storage/entities.js';
import { createADR, getADRById } from '../storage/adrs.js';
import { createRelationship } from '../storage/relationships.js';
import { rollbackTransaction, type RollbackResult } from './rollback.js';
import { validateADRInput } from '../types/adr.js';
import { generateId } from '../utils/index.js';

export interface RelationshipKey {
  from_id: string;
  to_id: string;
  type: Relationship['type'];
}

export interface TransactionContext {
  /** Transaction chain */
  chain: Chain;

  /** Created entities (for rollback) */
  createdEntities: string[];

  /** Created relationships (for rollback) - stored as (from_id, to_id, type) tuples */
  createdRelationships: RelationshipKey[];

  /** Created ADR (for rollback) */
  createdADR: string | null;

  /** Original entity states (for rollback) */
  originalEntities: Map<string, Entity>;
}

export interface TransactionOptions {
  /** Transaction name */
  name: string;

  /** Transaction type */
  type?: ChainType;
}

export interface TransactionResult {
  success: boolean;
  chain: Chain;
  entities: string[];
  errors: string[];
}

/**
 * Start a new transaction
 */
export async function startTransaction(
  storage: Storage,
  options: TransactionOptions
): Promise<TransactionContext> {
  const chain = await createChain(storage, {
    type: options.type ?? 'transaction',
    name: options.name
  });

  return {
    chain,
    createdEntities: [],
    createdRelationships: [],
    createdADR: null,
    originalEntities: new Map()
  };
}

/**
 * Get current transaction context by chain ID
 */
export async function getTransactionContext(
  storage: Storage,
  chainId: string
): Promise<TransactionContext | null> {
  const chain = await getChainById(storage, chainId);
  if (!chain) return null;

  // Reconstruct partial context (full context not persisted in MVP)
  return {
    chain,
    createdEntities: chain.entities_touched,
    createdRelationships: [],
    createdADR: chain.adr_id,
    originalEntities: new Map()
  };
}

/**
 * Add ADR to transaction (DEFINE phase)
 */
export async function addADRToTransaction(
  storage: Storage,
  ctx: TransactionContext,
  adrInput: Partial<ADRInput> & { acceptance_criteria: string[] }
): Promise<TransactionContext> {
  // Validate phase
  if (ctx.chain.phase !== 'DEFINE') {
    const error: AIVCSError = {
      code: ErrorCodes.INVALID_STATE_TRANSITION,
      message: `Cannot add ADR in ${ctx.chain.phase} phase, must be in DEFINE`
    };
    throw error;
  }

  // Build complete ADR input with defaults
  const completeInput: ADRInput = {
    entity_id: adrInput.entity_id ?? generateId('entity'),
    chain_id: adrInput.chain_id ?? ctx.chain.id,
    type: adrInput.type ?? 'feature',
    acceptance_criteria: adrInput.acceptance_criteria,
    context: adrInput.context,
    alternatives: adrInput.alternatives,
    consequences: adrInput.consequences,
    root_cause: adrInput.root_cause
  };

  // Validate ADR input
  const validation = validateADRInput(completeInput);
  if (!validation.valid) {
    const error: AIVCSError = {
      code: ErrorCodes.VALIDATION_FAILED,
      message: `Invalid ADR: ${validation.errors.join(', ')}`
    };
    throw error;
  }

  // Create ADR
  const adr = await createADR(storage, completeInput);

  // Link to chain
  const updatedChain = await setChainADR(storage, ctx.chain.id, adr.id);

  return {
    ...ctx,
    chain: updatedChain,
    createdADR: adr.id
  };
}

/**
 * Add entity to transaction
 */
export async function addEntityToTransaction(
  storage: Storage,
  ctx: TransactionContext,
  entityInput: EntityInput
): Promise<{ ctx: TransactionContext; entity: Entity }> {
  // Check if entity exists
  const existing = await getEntityByName(storage, entityInput.name);

  let entity: Entity;

  if (existing) {
    // Store original for rollback
    ctx.originalEntities.set(existing.id, { ...existing });

    // Update existing entity
    entity = await updateEntity(storage, existing.id, {
      kind: entityInput.kind,
      source: entityInput.source,
      parent_id: entityInput.parent_id,
      file_path: entityInput.file_path,
      version_ns: entityInput.version_ns
    });
  } else {
    // Create new entity
    entity = await createEntity(storage, entityInput);
    ctx.createdEntities.push(entity.id);
  }

  // Track in chain
  const updatedChain = await addEntityToChain(storage, ctx.chain.id, entity.id);

  return {
    ctx: { ...ctx, chain: updatedChain },
    entity
  };
}

/**
 * Add relationship to transaction
 */
export async function addRelationshipToTransaction(
  storage: Storage,
  ctx: TransactionContext,
  relationship: {
    from_id: string;
    to_id: string;
    type: Relationship['type'];
    metadata?: Record<string, unknown>;
  }
): Promise<TransactionContext> {
  await createRelationship(storage, {
    from_id: relationship.from_id,
    to_id: relationship.to_id,
    type: relationship.type,
    metadata: relationship.metadata
  });
  ctx.createdRelationships.push({
    from_id: relationship.from_id,
    to_id: relationship.to_id,
    type: relationship.type
  });

  return ctx;
}

/**
 * Transition to SPECIFY phase
 */
export async function transitionToSpecify(
  storage: Storage,
  ctx: TransactionContext
): Promise<TransactionContext> {
  // Validate we have ADR with acceptance criteria
  if (!ctx.chain.adr_id) {
    const error: AIVCSError = {
      code: ErrorCodes.VALIDATION_FAILED,
      message: 'Cannot transition to SPECIFY: no ADR defined'
    };
    throw error;
  }

  const adr = await getADRById(storage, ctx.chain.adr_id);
  if (!adr || adr.acceptance_criteria.length === 0) {
    const error: AIVCSError = {
      code: ErrorCodes.VALIDATION_FAILED,
      message: 'Cannot transition to SPECIFY: ADR has no acceptance criteria'
    };
    throw error;
  }

  const updatedChain = await transitionChainPhase(storage, ctx.chain.id, 'SPECIFY');

  return { ...ctx, chain: updatedChain };
}

/**
 * Transition to IMPLEMENT phase
 */
export async function transitionToImplement(
  storage: Storage,
  ctx: TransactionContext,
  testProves: string[],
  options: { skipValidation?: boolean } = {}
): Promise<TransactionContext> {
  // Validate we have tests covering AC
  if (!ctx.chain.adr_id) {
    const error: AIVCSError = {
      code: ErrorCodes.VALIDATION_FAILED,
      message: 'Cannot transition to IMPLEMENT: no ADR defined'
    };
    throw error;
  }

  const adr = await getADRById(storage, ctx.chain.adr_id);
  if (!adr) {
    const error: AIVCSError = {
      code: ErrorCodes.VALIDATION_FAILED,
      message: 'Cannot transition to IMPLEMENT: ADR not found'
    };
    throw error;
  }

  // Skip validation for quick commits / internal operations
  if (!options.skipValidation) {
    // Import validateTestProves dynamically to avoid circular dependency
    const { validateTestProves } = await import('../validator/test-proves.js');
    const coverage = validateTestProves(adr.acceptance_criteria, testProves);

    if (!coverage.valid) {
      const error: AIVCSError = {
        code: ErrorCodes.VALIDATION_FAILED,
        message: `Test coverage validation failed: ${coverage.errors.join(', ')}`
      };
      throw error;
    }
  }

  const updatedChain = await transitionChainPhase(storage, ctx.chain.id, 'IMPLEMENT');

  return { ...ctx, chain: updatedChain };
}

/**
 * Commit the transaction
 */
export async function commitTransaction(
  storage: Storage,
  ctx: TransactionContext
): Promise<TransactionResult> {
  // Check for conflicts
  const conflicts = await checkChainConflicts(storage, ctx.chain.id);
  if (conflicts.hasConflicts) {
    // Mark as blocked
    await transitionChainPhase(storage, ctx.chain.id, 'BLOCKED');

    return {
      success: false,
      chain: (await getChainById(storage, ctx.chain.id))!,
      entities: ctx.chain.entities_touched,
      errors: [`Conflicts detected with entities: ${conflicts.conflictingEntities.join(', ')}`]
    };
  }

  // Commit chain
  const committedChain = await commitChain(storage, ctx.chain.id);

  return {
    success: true,
    chain: committedChain,
    entities: ctx.chain.entities_touched,
    errors: []
  };
}

/**
 * Abort and rollback the transaction
 */
export async function abortTransaction(
  storage: Storage,
  ctx: TransactionContext,
  reason?: string
): Promise<RollbackResult> {
  // Perform rollback
  const rollbackResult = await rollbackTransaction(storage, ctx);

  // Mark chain as abandoned
  await abandonChain(storage, ctx.chain.id);

  return {
    ...rollbackResult,
    reason: reason ?? 'Transaction aborted'
  };
}

/**
 * Get transaction status
 */
export async function getTransactionStatus(
  storage: Storage,
  chainId: string
): Promise<{
  phase: ChainPhase;
  entitiesCount: number;
  hasADR: boolean;
  isComplete: boolean;
  isBlocked: boolean;
}> {
  const chain = await getChainById(storage, chainId);
  if (!chain) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Transaction not found: ${chainId}`
    };
    throw error;
  }

  return {
    phase: chain.phase,
    entitiesCount: chain.entities_touched.length,
    hasADR: chain.adr_id !== null,
    isComplete: chain.phase === 'COMMITTED',
    isBlocked: chain.phase === 'BLOCKED'
  };
}

/**
 * Resume a blocked transaction after conflict resolution
 */
export async function resumeBlockedTransaction(
  storage: Storage,
  chainId: string
): Promise<TransactionContext> {
  const chain = await getChainById(storage, chainId);
  if (!chain) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Transaction not found: ${chainId}`
    };
    throw error;
  }

  if (chain.phase !== 'BLOCKED') {
    const error: AIVCSError = {
      code: ErrorCodes.INVALID_STATE_TRANSITION,
      message: `Transaction is not blocked, current phase: ${chain.phase}`
    };
    throw error;
  }

  // Transition back to IMPLEMENT
  const updatedChain = await transitionChainPhase(storage, chainId, 'IMPLEMENT');

  return {
    chain: updatedChain,
    createdEntities: chain.entities_touched,
    createdRelationships: [],
    createdADR: chain.adr_id,
    originalEntities: new Map()
  };
}
