/**
 * aivcs_set_file - Update file contents
 *
 * Updates the source of entities based on file content.
 * Parses the file and updates corresponding entities.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import { getEntityByName, createEntity, updateEntity } from '../../storage/entities.js';
import { parseTypeScript, extractDataFlow } from '../../parser/index.js';
import { generateEmbedding } from '../../parser/embedding.js';
import {
  inferEntityName,
  DEFAULT_CONFIG
} from '../../renderer/path.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_set_file',
    description: 'Update entities based on file content. Parses TypeScript and updates corresponding entities.',
    inputSchema: {
      type: 'object',
      properties: {
        path: {
          type: 'string',
          description: 'File path (e.g., "src/auth/login.ts")'
        },
        content: {
          type: 'string',
          description: 'File content'
        },
        createMissing: {
          type: 'boolean',
          description: 'Create entities that don\'t exist (default: true)'
        }
      },
      required: ['path', 'content']
    }
  };
}

interface SetFileArgs {
  path: string;
  content: string;
  createMissing?: boolean;
}

/**
 * Handle aivcs_set_file tool call
 */
export async function handleSetFile(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const { path, content, createMissing = true } = args as unknown as SetFileArgs;

  if (!path) {
    return {
      content: [{ type: 'text', text: 'Error: path is required' }],
      isError: true
    };
  }

  if (!content) {
    return {
      content: [{ type: 'text', text: 'Error: content is required' }],
      isError: true
    };
  }

  try {
    // Infer module name from path
    const moduleName = inferEntityName(path, DEFAULT_CONFIG);

    // Parse TypeScript content
    const parseResult = parseTypeScript(content);
    const dataFlow = extractDataFlow(parseResult, moduleName);

    if (dataFlow.entities.length === 0) {
      return {
        content: [{
          type: 'text',
          text: 'No entities found in file content'
        }]
      };
    }

    const created: string[] = [];
    const updated: string[] = [];
    const skipped: string[] = [];

    // Process each entity
    for (const entityInput of dataFlow.entities) {
      const existing = await getEntityByName(storage, entityInput.name);

      if (existing) {
        // Update existing entity
        const embedding = await generateEmbedding(entityInput.source || entityInput.name);

        await updateEntity(storage, existing.id, {
          source: entityInput.source,
          kind: entityInput.kind,
          embedding,
          file_path: path
        });

        updated.push(entityInput.name);
      } else if (createMissing) {
        // Create new entity
        const embedding = await generateEmbedding(entityInput.source || entityInput.name);

        await createEntity(storage, {
          ...entityInput,
          file_path: path
        });

        // Update embedding after creation
        const newEntity = await getEntityByName(storage, entityInput.name);
        if (newEntity) {
          await updateEntity(storage, newEntity.id, { embedding });
        }

        created.push(entityInput.name);
      } else {
        skipped.push(entityInput.name);
      }
    }

    const response = {
      path,
      moduleName,
      entities: {
        total: dataFlow.entities.length,
        created,
        updated,
        skipped
      },
      types: dataFlow.types.length,
      relationships: dataFlow.relationships.length
    };

    return {
      content: [{
        type: 'text',
        text: JSON.stringify(response, null, 2)
      }]
    };
  } catch (err) {
    return {
      content: [{ type: 'text', text: `Failed to set file: ${err}` }],
      isError: true
    };
  }
}
