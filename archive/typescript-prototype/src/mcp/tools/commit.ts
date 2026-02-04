/**
 * aivcs_commit - Commit changes
 *
 * Commits an entity with ADR, acceptance criteria, tests, and implementation.
 * Validates the commit through the full pipeline.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import type { ADRType } from '../../types/index.js';
import { commit, type CommitInput } from '../../transaction/commit.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_commit',
    description: 'Commit an entity with ADR, acceptance criteria, tests, and implementation. Validates through the full pipeline.',
    inputSchema: {
      type: 'object',
      properties: {
        entityName: {
          type: 'string',
          description: 'Entity name (e.g., "auth.login")'
        },
        type: {
          type: 'string',
          enum: ['feature', 'bugfix', 'refactor', 'typo', 'test', 'docs'],
          description: 'Type of change (default: feature)'
        },
        acceptance_criteria: {
          type: 'array',
          items: { type: 'string' },
          description: 'Acceptance criteria for this change'
        },
        context: {
          type: 'string',
          description: 'Why this change is being made'
        },
        root_cause: {
          type: 'string',
          description: 'Root cause (required for bugfix type)'
        },
        testSource: {
          type: 'string',
          description: 'Test source code'
        },
        testProves: {
          type: 'array',
          items: { type: 'string' },
          description: 'Test names that prove each AC (must match AC prefixes)'
        },
        implementationSource: {
          type: 'string',
          description: 'Implementation source code'
        },
        kind: {
          type: 'string',
          enum: ['function', 'class', 'type', 'module', 'test', 'method'],
          description: 'Entity kind (auto-detected if not provided)'
        },
        skipTests: {
          type: 'boolean',
          description: 'Skip test execution (validation still runs)'
        }
      },
      required: ['entityName', 'acceptance_criteria']
    }
  };
}

interface CommitArgs {
  entityName: string;
  type?: ADRType;
  acceptance_criteria: string[];
  context?: string;
  root_cause?: string;
  testSource?: string;
  testProves?: string[];
  implementationSource?: string;
  kind?: CommitInput['kind'];
  skipTests?: boolean;
}

/**
 * Handle aivcs_commit tool call
 */
export async function handleCommit(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const {
    entityName,
    type = 'feature',
    acceptance_criteria,
    context,
    root_cause,
    testSource,
    testProves,
    implementationSource,
    kind,
    skipTests = false
  } = args as unknown as CommitArgs;

  // Validate required fields
  if (!entityName) {
    return {
      content: [{ type: 'text', text: 'Error: entityName is required' }],
      isError: true
    };
  }

  if (!acceptance_criteria || acceptance_criteria.length === 0) {
    return {
      content: [{ type: 'text', text: 'Error: acceptance_criteria is required and must be non-empty' }],
      isError: true
    };
  }

  // Validate bugfix has root_cause
  if (type === 'bugfix' && !root_cause) {
    return {
      content: [{ type: 'text', text: 'Error: root_cause is required for bugfix type' }],
      isError: true
    };
  }

  try {
    // Build commit input
    const input: CommitInput = {
      entityName,
      adr: {
        entity_id: '', // Will be set during commit
        chain_id: '', // Will be set during commit
        type,
        acceptance_criteria,
        context,
        root_cause
      },
      testSource,
      testProves,
      implementationSource,
      kind
    };

    // Execute commit
    const result = await commit(storage, input, { skipTests });

    if (!result.success) {
      return {
        content: [{
          type: 'text',
          text: JSON.stringify({
            success: false,
            errors: result.errors,
            validationErrors: result.validationErrors,
            warnings: result.validationWarnings
          }, null, 2)
        }],
        isError: true
      };
    }

    // Format success response
    const response = {
      success: true,
      entity: result.entity ? {
        name: result.entity.name,
        id: result.entity.id,
        kind: result.entity.kind,
        state: result.entity.state
      } : null,
      chain: {
        id: result.chain.id,
        phase: result.chain.phase
      },
      warnings: result.validationWarnings
    };

    return {
      content: [{
        type: 'text',
        text: JSON.stringify(response, null, 2)
      }]
    };
  } catch (err) {
    return {
      content: [{ type: 'text', text: `Commit failed: ${err}` }],
      isError: true
    };
  }
}
