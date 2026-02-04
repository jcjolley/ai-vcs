/**
 * aivcs_search - Semantic search for entities
 *
 * Search entities using natural language queries.
 * Uses embeddings for semantic similarity matching.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import type { EntityKind, EntityState } from '../../types/index.js';
import { searchEntities, listEntities } from '../../storage/entities.js';
import { generateEmbedding } from '../../parser/embedding.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_search',
    description: 'Search for entities using natural language. Returns matching entities ranked by relevance.',
    inputSchema: {
      type: 'object',
      properties: {
        query: {
          type: 'string',
          description: 'Natural language search query (e.g., "authentication functions")'
        },
        kind: {
          type: 'string',
          enum: ['function', 'class', 'type', 'module', 'test', 'method'],
          description: 'Filter by entity kind'
        },
        state: {
          type: 'string',
          enum: ['DEFINED', 'SPECIFIED', 'IMPLEMENTED', 'FAILING', 'DEPRECATED'],
          description: 'Filter by entity state'
        },
        limit: {
          type: 'number',
          description: 'Maximum results to return (default: 10)'
        }
      },
      required: ['query']
    }
  };
}

interface SearchArgs {
  query: string;
  kind?: EntityKind;
  state?: EntityState;
  limit?: number;
}

/**
 * Handle aivcs_search tool call
 */
export async function handleSearch(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const { query, kind, state, limit = 10 } = args as unknown as SearchArgs;

  if (!query || typeof query !== 'string') {
    return {
      content: [{ type: 'text', text: 'Error: query is required' }],
      isError: true
    };
  }

  try {
    // Generate embedding for query
    const queryEmbedding = await generateEmbedding(query);

    // Search with semantic similarity
    const results = await searchEntities(storage, queryEmbedding, {
      kind,
      state,
      limit
    });

    if (results.length === 0) {
      // Fall back to listing all entities if no semantic matches
      const allEntities = await listEntities(storage, { kind, state, limit });

      if (allEntities.length === 0) {
        return {
          content: [{
            type: 'text',
            text: 'No entities found matching the criteria'
          }]
        };
      }

      // Simple text matching fallback
      const queryLower = query.toLowerCase();
      const textMatches = allEntities.filter(e =>
        e.name.toLowerCase().includes(queryLower) ||
        e.source?.toLowerCase().includes(queryLower)
      );

      if (textMatches.length === 0) {
        return {
          content: [{
            type: 'text',
            text: `No entities found matching "${query}". Try a different search term.`
          }]
        };
      }

      const response = textMatches.map(entity => ({
        name: entity.name,
        kind: entity.kind,
        state: entity.state,
        id: entity.id
      }));

      return {
        content: [{
          type: 'text',
          text: JSON.stringify({
            query,
            matchType: 'text',
            count: response.length,
            results: response
          }, null, 2)
        }]
      };
    }

    // Format semantic search results
    const response = results.map(entity => ({
      name: entity.name,
      kind: entity.kind,
      state: entity.state,
      id: entity.id,
      score: Math.round((1 - entity.score) * 100) / 100  // Convert distance to similarity
    }));

    return {
      content: [{
        type: 'text',
        text: JSON.stringify({
          query,
          matchType: 'semantic',
          count: response.length,
          results: response
        }, null, 2)
      }]
    };
  } catch (err) {
    // If embedding generation fails, fall back to text search
    const allEntities = await listEntities(storage, { kind, state, limit: 100 });
    const queryLower = query.toLowerCase();

    const textMatches = allEntities
      .filter(e =>
        e.name.toLowerCase().includes(queryLower) ||
        e.source?.toLowerCase().includes(queryLower)
      )
      .slice(0, limit);

    if (textMatches.length === 0) {
      return {
        content: [{
          type: 'text',
          text: `No entities found matching "${query}".`
        }]
      };
    }

    const response = textMatches.map(entity => ({
      name: entity.name,
      kind: entity.kind,
      state: entity.state,
      id: entity.id
    }));

    return {
      content: [{
        type: 'text',
        text: JSON.stringify({
          query,
          matchType: 'text',
          count: response.length,
          results: response
        }, null, 2)
      }]
    };
  }
}
