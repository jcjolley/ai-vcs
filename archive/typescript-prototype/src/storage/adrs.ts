/**
 * ADR storage operations
 */

import type { Storage } from './lance.js';
import type { ADR, ADRInput, ADRType, Alternative } from '../types/index.js';
import { generateId, now } from '../utils/index.js';
import { validateADRInput, ErrorCodes, type AIVCSError } from '../types/index.js';

/**
 * Convert storage row to ADR object
 */
function rowToADR(row: Record<string, unknown>): ADR {
  return {
    id: row.id as string,
    entity_id: row.entity_id as string,
    chain_id: row.chain_id as string,
    acceptance_criteria: JSON.parse(row.acceptance_criteria as string || '[]'),
    type: row.type as ADRType,
    context: row.context as string | null,
    alternatives: row.alternatives ? JSON.parse(row.alternatives as string) : null,
    consequences: row.consequences ? JSON.parse(row.consequences as string) : null,
    root_cause: row.root_cause as string | null,
    created_at: row.created_at as number
  };
}

/**
 * Convert ADR to storage row
 */
function adrToRow(adr: ADR): Record<string, unknown> {
  return {
    id: adr.id,
    entity_id: adr.entity_id,
    chain_id: adr.chain_id,
    acceptance_criteria: JSON.stringify(adr.acceptance_criteria),
    type: adr.type,
    context: adr.context,
    alternatives: adr.alternatives ? JSON.stringify(adr.alternatives) : null,
    consequences: adr.consequences ? JSON.stringify(adr.consequences) : null,
    root_cause: adr.root_cause,
    created_at: adr.created_at
  };
}

/**
 * Create a new ADR
 */
export async function createADR(
  storage: Storage,
  input: ADRInput
): Promise<ADR> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  // Validate input
  const validation = validateADRInput(input);
  if (!validation.valid) {
    const error: AIVCSError = {
      code: ErrorCodes.VALIDATION_FAILED,
      message: 'Invalid ADR input',
      details: {
        suggestions: validation.errors
      }
    };
    throw error;
  }

  const adr: ADR = {
    id: generateId('adr'),
    entity_id: input.entity_id,
    chain_id: input.chain_id,
    acceptance_criteria: input.acceptance_criteria,
    type: input.type,
    context: input.context ?? null,
    alternatives: input.alternatives ?? null,
    consequences: input.consequences ?? null,
    root_cause: input.root_cause ?? null,
    created_at: now()
  };

  await table.add([adrToRow(adr)]);

  return adr;
}

/**
 * Get ADR by ID
 */
export async function getADRById(
  storage: Storage,
  id: string
): Promise<ADR | null> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  const results = await table
    .query()
    .where(`id = '${id}'`)
    .limit(1)
    .toArray();

  if (results.length === 0) return null;

  return rowToADR(results[0]);
}

/**
 * Get ADRs for an entity
 */
export async function getADRsByEntity(
  storage: Storage,
  entityId: string,
  options: { limit?: number } = {}
): Promise<ADR[]> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  let query = table.query().where(`entity_id = '${entityId}'`);

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  // Sort by created_at descending (most recent first)
  return results
    .map(rowToADR)
    .sort((a, b) => b.created_at - a.created_at);
}

/**
 * Get ADRs for a chain
 */
export async function getADRsByChain(
  storage: Storage,
  chainId: string
): Promise<ADR[]> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  const results = await table
    .query()
    .where(`chain_id = '${chainId}'`)
    .toArray();

  return results.map(rowToADR);
}

/**
 * Get most recent ADR for an entity
 */
export async function getLatestADR(
  storage: Storage,
  entityId: string
): Promise<ADR | null> {
  const adrs = await getADRsByEntity(storage, entityId, { limit: 1 });
  return adrs.length > 0 ? adrs[0] : null;
}

/**
 * Update an ADR's entity_id
 */
export async function updateADREntityId(
  storage: Storage,
  adrId: string,
  entityId: string
): Promise<ADR | null> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  const existing = await getADRById(storage, adrId);
  if (!existing) return null;

  const updated: ADR = {
    ...existing,
    entity_id: entityId
  };

  // LanceDB doesn't have update, so delete and re-add
  await table.delete(`id = '${adrId}'`);
  await table.add([adrToRow(updated)]);

  return updated;
}

/**
 * Delete an ADR
 */
export async function deleteADR(
  storage: Storage,
  id: string
): Promise<boolean> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  const existing = await getADRById(storage, id);
  if (!existing) return false;

  await table.delete(`id = '${id}'`);
  return true;
}

/**
 * Delete all ADRs for an entity
 */
export async function deleteEntityADRs(
  storage: Storage,
  entityId: string
): Promise<number> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  const adrs = await getADRsByEntity(storage, entityId);
  const count = adrs.length;

  await table.delete(`entity_id = '${entityId}'`);

  return count;
}

/**
 * Delete all ADRs for a chain
 */
export async function deleteChainADRs(
  storage: Storage,
  chainId: string
): Promise<number> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  const adrs = await getADRsByChain(storage, chainId);
  const count = adrs.length;

  await table.delete(`chain_id = '${chainId}'`);

  return count;
}

/**
 * List ADRs with optional filters
 */
export async function listADRs(
  storage: Storage,
  options: {
    type?: ADRType;
    entity_id?: string;
    chain_id?: string;
    limit?: number;
  } = {}
): Promise<ADR[]> {
  const table = storage.tables.adrs;
  if (!table) throw new Error('ADRs table not initialized');

  let query = table.query();
  const conditions: string[] = [];

  if (options.type) {
    conditions.push(`type = '${options.type}'`);
  }

  if (options.entity_id) {
    conditions.push(`entity_id = '${options.entity_id}'`);
  }

  if (options.chain_id) {
    conditions.push(`chain_id = '${options.chain_id}'`);
  }

  if (conditions.length > 0) {
    query = query.where(conditions.join(' AND '));
  }

  if (options.limit) {
    query = query.limit(options.limit);
  }

  const results = await query.toArray();

  return results.map(rowToADR);
}

/**
 * Get acceptance criteria for an entity (from latest ADR)
 */
export async function getAcceptanceCriteria(
  storage: Storage,
  entityId: string
): Promise<string[] | null> {
  const adr = await getLatestADR(storage, entityId);
  return adr?.acceptance_criteria ?? null;
}

/**
 * Search ADRs by content
 */
export async function searchADRs(
  storage: Storage,
  query: string,
  options: { limit?: number } = {}
): Promise<ADR[]> {
  // For MVP, get all ADRs and filter in memory
  const allADRs = await listADRs(storage, { limit: 1000 });

  const lowercaseQuery = query.toLowerCase();

  const matches = allADRs.filter(adr => {
    // Search in acceptance_criteria
    if (adr.acceptance_criteria.some(ac =>
      ac.toLowerCase().includes(lowercaseQuery)
    )) {
      return true;
    }

    // Search in context
    if (adr.context?.toLowerCase().includes(lowercaseQuery)) {
      return true;
    }

    return false;
  });

  return matches.slice(0, options.limit ?? 20);
}
