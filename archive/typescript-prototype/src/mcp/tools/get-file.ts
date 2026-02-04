/**
 * aivcs_get_file - Get rendered file contents
 *
 * Returns the rendered contents of a source file.
 * Files are rendered from entities, not stored directly.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import { listEntities } from '../../storage/entities.js';
import { renderEntities } from '../../renderer/render.js';
import {
  inferFilePath,
  inferModulePath,
  inferEntityName,
  DEFAULT_CONFIG
} from '../../renderer/path.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_get_file',
    description: 'Get the rendered contents of a source file. Files are rendered from entities.',
    inputSchema: {
      type: 'object',
      properties: {
        path: {
          type: 'string',
          description: 'File path (e.g., "src/auth/login.ts")'
        },
        entity: {
          type: 'string',
          description: 'Entity name to infer file path from (e.g., "auth.login")'
        }
      },
      oneOf: [
        { required: ['path'] },
        { required: ['entity'] }
      ]
    }
  };
}

interface GetFileArgs {
  path?: string;
  entity?: string;
}

/**
 * Handle aivcs_get_file tool call
 */
export async function handleGetFile(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const { path, entity } = args as GetFileArgs;

  // Determine file path
  let filePath: string;

  if (path) {
    filePath = path;
  } else if (entity) {
    // Infer path from entity name
    // Create a mock entity to use the path inference
    const mockEntity = {
      id: '',
      name: entity,
      kind: 'function' as const,
      parent_id: null,
      source: null,
      state: 'DEFINED' as const,
      embedding: [],
      version_ns: null,
      previous_names: [],
      file_path: null,
      created_at: 0,
      modified_at: 0
    };

    filePath = inferFilePath(mockEntity, DEFAULT_CONFIG);
  } else {
    return {
      content: [{ type: 'text', text: 'Error: Either path or entity is required' }],
      isError: true
    };
  }

  try {
    // Get all entities
    const allEntities = await listEntities(storage);

    // Find entities for this file path
    const fileEntities = allEntities.filter(e => {
      const entityPath = e.kind === 'module'
        ? inferModulePath(e, DEFAULT_CONFIG)
        : inferFilePath(e, DEFAULT_CONFIG);
      return entityPath === filePath;
    });

    if (fileEntities.length === 0) {
      // Try to find by entity name
      const entityName = inferEntityName(filePath, DEFAULT_CONFIG);
      const byName = allEntities.filter(e =>
        e.name === entityName ||
        e.name.startsWith(`${entityName}.`)
      );

      if (byName.length === 0) {
        return {
          content: [{
            type: 'text',
            text: `No entities found for file: ${filePath}`
          }]
        };
      }

      // Render entities
      const results = await renderEntities(storage, byName.map(e => e.id));

      if (results.length === 0) {
        return {
          content: [{
            type: 'text',
            text: `Could not render file: ${filePath}`
          }]
        };
      }

      const result = results[0];
      return {
        content: [{
          type: 'text',
          text: JSON.stringify({
            path: result.path,
            entities: result.entities,
            content: result.content
          }, null, 2)
        }]
      };
    }

    // Render entities
    const results = await renderEntities(storage, fileEntities.map(e => e.id));

    if (results.length === 0) {
      return {
        content: [{
          type: 'text',
          text: `Could not render file: ${filePath}`
        }]
      };
    }

    const result = results.find(r => r.path === filePath) || results[0];

    return {
      content: [{
        type: 'text',
        text: JSON.stringify({
          path: result.path,
          entities: result.entities,
          content: result.content
        }, null, 2)
      }]
    };
  } catch (err) {
    return {
      content: [{ type: 'text', text: `Failed to get file: ${err}` }],
      isError: true
    };
  }
}
