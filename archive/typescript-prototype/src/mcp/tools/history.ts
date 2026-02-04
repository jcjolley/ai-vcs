/**
 * aivcs_history - Get entity history
 *
 * Returns the history of changes to an entity,
 * including ADRs, state transitions, and commits.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import { getEntityById, getEntityByName } from '../../storage/entities.js';
import { getADRsByEntity } from '../../storage/adrs.js';
import { getChainsForEntity } from '../../storage/chains.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_history',
    description: 'Get the history of changes to an entity, including ADRs, state transitions, and commits.',
    inputSchema: {
      type: 'object',
      properties: {
        entity: {
          type: 'string',
          description: 'Entity name or ID'
        },
        limit: {
          type: 'number',
          description: 'Maximum number of history entries (default: 20)'
        },
        include: {
          type: 'array',
          items: {
            type: 'string',
            enum: ['adrs', 'chains', 'names', 'all']
          },
          description: 'What to include in history (default: all)'
        }
      },
      required: ['entity']
    }
  };
}

interface HistoryArgs {
  entity: string;
  limit?: number;
  include?: string[];
}

/**
 * Handle aivcs_history tool call
 */
export async function handleHistory(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const { entity: entityRef, limit = 20, include = ['all'] } = args as unknown as HistoryArgs;

  if (!entityRef) {
    return {
      content: [{ type: 'text', text: 'Error: entity is required' }],
      isError: true
    };
  }

  // Resolve entity
  let entity = await getEntityById(storage, entityRef);
  if (!entity) {
    entity = await getEntityByName(storage, entityRef);
  }

  if (!entity) {
    return {
      content: [{ type: 'text', text: `Entity not found: ${entityRef}` }],
      isError: true
    };
  }

  const includeSet = new Set(include);
  const includeAll = includeSet.has('all');

  const response: Record<string, unknown> = {
    entity: {
      name: entity.name,
      id: entity.id,
      kind: entity.kind,
      state: entity.state,
      created_at: entity.created_at,
      modified_at: entity.modified_at
    }
  };

  // Include previous names
  if (includeAll || includeSet.has('names')) {
    response.previousNames = entity.previous_names;
  }

  // Include ADR history
  if (includeAll || includeSet.has('adrs')) {
    const adrs = await getADRsByEntity(storage, entity.id, { limit });
    response.adrs = adrs.map(adr => ({
      id: adr.id,
      type: adr.type,
      acceptance_criteria: adr.acceptance_criteria,
      context: adr.context,
      created_at: adr.created_at
    }));
  }

  // Include chain history
  if (includeAll || includeSet.has('chains')) {
    const chains = await getChainsForEntity(storage, entity.id);
    response.chains = chains
      .sort((a, b) => b.started_at - a.started_at)
      .slice(0, limit)
      .map(chain => ({
        id: chain.id,
        name: chain.name,
        type: chain.type,
        phase: chain.phase,
        started_at: chain.started_at,
        committed_at: chain.committed_at
      }));
  }

  // Build timeline
  const timeline: Array<{
    type: string;
    timestamp: number;
    description: string;
  }> = [];

  // Add creation event
  timeline.push({
    type: 'created',
    timestamp: entity.created_at,
    description: `Entity "${entity.name}" created as ${entity.kind}`
  });

  // Add ADR events
  if (response.adrs) {
    for (const adr of response.adrs as Array<{ id: string; type: string; created_at: number }>) {
      timeline.push({
        type: 'adr',
        timestamp: adr.created_at,
        description: `ADR ${adr.type}: ${adr.id}`
      });
    }
  }

  // Add chain events
  if (response.chains) {
    for (const chain of response.chains as Array<{ id: string; name: string; phase: string; started_at: number; committed_at: number | null }>) {
      timeline.push({
        type: 'chain_start',
        timestamp: chain.started_at,
        description: `Started: ${chain.name}`
      });

      if (chain.committed_at) {
        timeline.push({
          type: 'chain_commit',
          timestamp: chain.committed_at,
          description: `Committed: ${chain.name} (${chain.phase})`
        });
      }
    }
  }

  // Add name change events
  for (let i = 0; i < entity.previous_names.length; i++) {
    const prevName = entity.previous_names[i];
    const nextName = i < entity.previous_names.length - 1
      ? entity.previous_names[i + 1]
      : entity.name;

    // We don't have exact timestamps for name changes, estimate
    timeline.push({
      type: 'rename',
      timestamp: entity.created_at + i + 1, // Approximate
      description: `Renamed from "${prevName}" to "${nextName}"`
    });
  }

  // Sort timeline by timestamp (descending)
  timeline.sort((a, b) => b.timestamp - a.timestamp);
  response.timeline = timeline.slice(0, limit);

  return {
    content: [{
      type: 'text',
      text: JSON.stringify(response, null, 2)
    }]
  };
}
