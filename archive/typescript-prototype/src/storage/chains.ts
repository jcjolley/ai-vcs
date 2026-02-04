/**
 * Chain storage operations
 */

import type { Storage } from './lance.js';
import type { Chain, ChainInput, ChainType, ChainPhase } from '../types/index.js';
import { generateId, now } from '../utils/index.js';
import { canTransitionPhase, isTerminalPhase, ErrorCodes, type AIVCSError } from '../types/index.js';
import { getStorageVersion } from './lance.js';

/**
 * Convert storage row to Chain object
 */
function rowToChain(row: Record<string, unknown>): Chain {
  return {
    id: row.id as string,
    type: row.type as ChainType,
    name: row.name as string,
    phase: row.phase as ChainPhase,
    entities_touched: JSON.parse(row.entities_touched as string || '[]'),
    types_touched: JSON.parse(row.types_touched as string || '[]'),
    adr_id: row.adr_id as string | null,
    started_at: row.started_at as number,
    committed_at: row.committed_at as number | null,
    base_version: row.base_version as number
  };
}

/**
 * Convert Chain to storage row
 */
function chainToRow(chain: Chain): Record<string, unknown> {
  return {
    id: chain.id,
    type: chain.type,
    name: chain.name,
    phase: chain.phase,
    entities_touched: JSON.stringify(chain.entities_touched),
    types_touched: JSON.stringify(chain.types_touched),
    adr_id: chain.adr_id,
    started_at: chain.started_at,
    committed_at: chain.committed_at,
    base_version: chain.base_version
  };
}

/**
 * Create a new chain (transaction)
 */
export async function createChain(
  storage: Storage,
  input: ChainInput
): Promise<Chain> {
  const table = storage.tables.chains;
  if (!table) throw new Error('Chains table not initialized');

  const chain: Chain = {
    id: generateId('transaction'),
    type: input.type,
    name: input.name,
    phase: 'DEFINE',
    entities_touched: [],
    types_touched: [],
    adr_id: null,
    started_at: now(),
    committed_at: null,
    base_version: input.base_version ?? await getStorageVersion(storage)
  };

  await table.add([chainToRow(chain)]);

  return chain;
}

/**
 * Get chain by ID
 */
export async function getChainById(
  storage: Storage,
  id: string
): Promise<Chain | null> {
  const table = storage.tables.chains;
  if (!table) throw new Error('Chains table not initialized');

  const results = await table
    .query()
    .where(`id = '${id}'`)
    .limit(1)
    .toArray();

  if (results.length === 0) return null;

  return rowToChain(results[0]);
}

/**
 * Update a chain
 */
export async function updateChain(
  storage: Storage,
  id: string,
  updates: Partial<Omit<Chain, 'id' | 'started_at' | 'base_version'>>
): Promise<Chain> {
  const table = storage.tables.chains;
  if (!table) throw new Error('Chains table not initialized');

  const existing = await getChainById(storage, id);
  if (!existing) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Chain not found: ${id}`
    };
    throw error;
  }

  const updated: Chain = {
    ...existing,
    ...updates
  };

  await table.delete(`id = '${id}'`);
  await table.add([chainToRow(updated)]);

  return updated;
}

/**
 * Transition chain phase
 */
export async function transitionChainPhase(
  storage: Storage,
  id: string,
  newPhase: ChainPhase
): Promise<Chain> {
  const chain = await getChainById(storage, id);
  if (!chain) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Chain not found: ${id}`
    };
    throw error;
  }

  if (!canTransitionPhase(chain.phase, newPhase)) {
    const error: AIVCSError = {
      code: ErrorCodes.INVALID_STATE_TRANSITION,
      message: `Invalid phase transition: ${chain.phase} → ${newPhase}`
    };
    throw error;
  }

  const updates: Partial<Chain> = { phase: newPhase };

  // Set committed_at for terminal states
  if (newPhase === 'COMMITTED') {
    updates.committed_at = now();
  }

  return updateChain(storage, id, updates);
}

/**
 * Add entity to chain's touched list
 */
export async function addEntityToChain(
  storage: Storage,
  chainId: string,
  entityId: string
): Promise<Chain> {
  const chain = await getChainById(storage, chainId);
  if (!chain) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Chain not found: ${chainId}`
    };
    throw error;
  }

  if (isTerminalPhase(chain.phase)) {
    const error: AIVCSError = {
      code: ErrorCodes.INVALID_STATE_TRANSITION,
      message: `Cannot modify chain in ${chain.phase} state`
    };
    throw error;
  }

  if (chain.entities_touched.includes(entityId)) {
    return chain;  // Already tracked
  }

  return updateChain(storage, chainId, {
    entities_touched: [...chain.entities_touched, entityId]
  });
}

/**
 * Add type to chain's touched list
 */
export async function addTypeToChain(
  storage: Storage,
  chainId: string,
  typeId: string
): Promise<Chain> {
  const chain = await getChainById(storage, chainId);
  if (!chain) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Chain not found: ${chainId}`
    };
    throw error;
  }

  if (isTerminalPhase(chain.phase)) {
    const error: AIVCSError = {
      code: ErrorCodes.INVALID_STATE_TRANSITION,
      message: `Cannot modify chain in ${chain.phase} state`
    };
    throw error;
  }

  if (chain.types_touched.includes(typeId)) {
    return chain;  // Already tracked
  }

  return updateChain(storage, chainId, {
    types_touched: [...chain.types_touched, typeId]
  });
}

/**
 * Set chain's ADR ID
 */
export async function setChainADR(
  storage: Storage,
  chainId: string,
  adrId: string
): Promise<Chain> {
  return updateChain(storage, chainId, { adr_id: adrId });
}

/**
 * Commit a chain
 */
export async function commitChain(
  storage: Storage,
  id: string
): Promise<Chain> {
  return transitionChainPhase(storage, id, 'COMMITTED');
}

/**
 * Abandon a chain
 */
export async function abandonChain(
  storage: Storage,
  id: string
): Promise<Chain> {
  return transitionChainPhase(storage, id, 'ABANDONED');
}

/**
 * Delete a chain
 */
export async function deleteChain(
  storage: Storage,
  id: string
): Promise<boolean> {
  const table = storage.tables.chains;
  if (!table) throw new Error('Chains table not initialized');

  const existing = await getChainById(storage, id);
  if (!existing) return false;

  await table.delete(`id = '${id}'`);
  return true;
}

/**
 * List chains with optional filters
 */
export async function listChains(
  storage: Storage,
  options: {
    type?: ChainType;
    phase?: ChainPhase | ChainPhase[];
    limit?: number;
  } = {}
): Promise<Chain[]> {
  const table = storage.tables.chains;
  if (!table) throw new Error('Chains table not initialized');

  let query = table.query();
  const conditions: string[] = [];

  if (options.type) {
    conditions.push(`type = '${options.type}'`);
  }

  if (options.phase) {
    const phases = Array.isArray(options.phase) ? options.phase : [options.phase];
    const phaseCondition = phases.map(p => `phase = '${p}'`).join(' OR ');
    conditions.push(`(${phaseCondition})`);
  }

  if (conditions.length > 0) {
    query = query.where(conditions.join(' AND '));
  }

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  return results.map(rowToChain);
}

/**
 * Get active (non-terminal) chains
 */
export async function getActiveChains(
  storage: Storage
): Promise<Chain[]> {
  return listChains(storage, {
    phase: ['DEFINE', 'SPECIFY', 'IMPLEMENT', 'BLOCKED']
  });
}

/**
 * Get chains touching a specific entity
 */
export async function getChainsForEntity(
  storage: Storage,
  entityId: string
): Promise<Chain[]> {
  // For MVP, get all chains and filter in memory
  const allChains = await listChains(storage, { limit: 1000 });

  return allChains.filter(chain =>
    chain.entities_touched.includes(entityId)
  );
}

/**
 * Check for conflicts with a chain's base version
 */
export async function checkChainConflicts(
  storage: Storage,
  chainId: string
): Promise<{
  hasConflicts: boolean;
  conflictingEntities: string[];
}> {
  const chain = await getChainById(storage, chainId);
  if (!chain) {
    const error: AIVCSError = {
      code: ErrorCodes.CHAIN_NOT_FOUND,
      message: `Chain not found: ${chainId}`
    };
    throw error;
  }

  // For MVP, we don't implement full conflict detection
  // Just check if there are other active chains touching same entities
  const activeChains = await getActiveChains(storage);

  const conflictingEntities: string[] = [];

  for (const otherChain of activeChains) {
    if (otherChain.id === chainId) continue;

    for (const entityId of chain.entities_touched) {
      if (otherChain.entities_touched.includes(entityId)) {
        conflictingEntities.push(entityId);
      }
    }
  }

  return {
    hasConflicts: conflictingEntities.length > 0,
    conflictingEntities: [...new Set(conflictingEntities)]
  };
}
