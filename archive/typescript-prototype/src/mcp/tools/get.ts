/**
 * aivcs_get - Get entity details
 *
 * Retrieves full details of an entity by name or ID,
 * including ADR, acceptance criteria, and relationships.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import { getEntityById, getEntityByName } from '../../storage/entities.js';
import { getLatestADR } from '../../storage/adrs.js';
import { getOutgoingRelationships, getIncomingRelationships } from '../../storage/relationships.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_get',
    description: 'Get full details of an entity including ADR, acceptance criteria, and relationships',
    inputSchema: {
      type: 'object',
      properties: {
        name: {
          type: 'string',
          description: 'Entity name (e.g., "auth.login")'
        },
        id: {
          type: 'string',
          description: 'Entity ID (e.g., "ent_01HXK5N2P3...")'
        },
        include: {
          type: 'array',
          items: {
            type: 'string',
            enum: ['source', 'adr', 'relationships', 'all']
          },
          description: 'What to include in response (default: all)'
        }
      },
      oneOf: [
        { required: ['name'] },
        { required: ['id'] }
      ]
    }
  };
}

interface GetArgs {
  name?: string;
  id?: string;
  include?: string[];
}

/**
 * Handle aivcs_get tool call
 */
export async function handleGet(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const { name, id, include = ['all'] } = args as GetArgs;

  // Get entity
  let entity;
  if (id) {
    entity = await getEntityById(storage, id);
  } else if (name) {
    entity = await getEntityByName(storage, name);
  } else {
    return {
      content: [{ type: 'text', text: 'Error: Either name or id is required' }],
      isError: true
    };
  }

  if (!entity) {
    return {
      content: [{ type: 'text', text: `Entity not found: ${name || id}` }],
      isError: true
    };
  }

  // Build response
  const includeSet = new Set(include);
  const includeAll = includeSet.has('all');

  const response: Record<string, unknown> = {
    id: entity.id,
    name: entity.name,
    kind: entity.kind,
    state: entity.state,
    created_at: entity.created_at,
    modified_at: entity.modified_at
  };

  // Include source
  if (includeAll || includeSet.has('source')) {
    response.source = entity.source;
  }

  // Include ADR and acceptance criteria
  if (includeAll || includeSet.has('adr')) {
    const adr = await getLatestADR(storage, entity.id);
    if (adr) {
      response.adr = {
        id: adr.id,
        type: adr.type,
        acceptance_criteria: adr.acceptance_criteria,
        context: adr.context
      };
    }
  }

  // Include relationships
  if (includeAll || includeSet.has('relationships')) {
    const outgoing = await getOutgoingRelationships(storage, entity.id);
    const incoming = await getIncomingRelationships(storage, entity.id);

    response.relationships = {
      outgoing: outgoing.map(r => ({
        type: r.type,
        to: r.to_id,
        metadata: r.metadata
      })),
      incoming: incoming.map(r => ({
        type: r.type,
        from: r.from_id,
        metadata: r.metadata
      }))
    };
  }

  return {
    content: [{
      type: 'text',
      text: JSON.stringify(response, null, 2)
    }]
  };
}
