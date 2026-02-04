/**
 * aivcs_whatIf - Impact analysis
 *
 * Analyzes the potential impact of changes to an entity.
 * Shows affected entities, breaking changes, and test coverage.
 */

import type { Tool, CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../../storage/lance.js';
import { getEntityById, getEntityByName } from '../../storage/entities.js';
import { whatIf } from '../../graph/impact.js';

/**
 * Tool definition for MCP
 */
export function getToolDefinition(): Tool {
  return {
    name: 'aivcs_whatIf',
    description: 'Analyze the impact of proposed changes to an entity. Shows contract changes, affected entities, and test implications.',
    inputSchema: {
      type: 'object',
      properties: {
        entity: {
          type: 'string',
          description: 'Entity name or ID to analyze'
        },
        proposedSource: {
          type: 'string',
          description: 'The proposed new source code for the entity'
        },
        includeTransitive: {
          type: 'boolean',
          description: 'Include transitive dependencies (default: true)'
        },
        depth: {
          type: 'number',
          description: 'How many levels of dependencies to analyze (default: 3, max: 10)'
        }
      },
      required: ['entity', 'proposedSource']
    }
  };
}

interface WhatIfArgs {
  entity: string;
  proposedSource: string;
  includeTransitive?: boolean;
  depth?: number;
}

/**
 * Handle aivcs_whatIf tool call
 */
export async function handleWhatIf(
  storage: Storage,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  const { entity: entityRef, proposedSource, includeTransitive = true, depth = 3 } = args as unknown as WhatIfArgs;

  if (!entityRef) {
    return {
      content: [{ type: 'text', text: 'Error: entity is required' }],
      isError: true
    };
  }

  if (!proposedSource) {
    return {
      content: [{ type: 'text', text: 'Error: proposedSource is required' }],
      isError: true
    };
  }

  try {
    // Run impact analysis
    const impact = await whatIf(storage, entityRef, proposedSource, {
      includeTransitive,
      includeTransitiveDepth: depth
    });

    // Calculate risk score based on breaking changes
    const breakingCount = impact.affectedEntities.filter(e => e.changeRequired === 'breaking').length;
    const totalCount = impact.affectedEntities.length;
    const riskScore = totalCount > 0 ? breakingCount / totalCount : 0;

    // Format response
    const response = {
      summary: impact.analysisSummary,
      contractChanges: impact.contractChanges,
      affectedEntities: impact.affectedEntities.map(e => ({
        id: e.entityId,
        name: e.entityName,
        depth: e.depth,
        reason: e.reason,
        changeRequired: e.changeRequired,
        autoFixable: e.autoFixable,
        suggestedFix: e.suggestedFix
      })),
      testImplications: impact.testImplications.map(t => ({
        id: t.testId,
        name: t.testName,
        stillValid: t.stillValid,
        reason: t.reason
      })),
      breakingChanges: impact.breakingChanges.map(b => ({
        severity: b.severity,
        description: b.description,
        affectedCount: b.affectedCount
      })),
      suggestions: impact.suggestions,
      metrics: {
        affectedCount: impact.affectedEntities.length,
        breakingCount,
        testCount: impact.testImplications.length,
        testsInvalid: impact.testImplications.filter(t => !t.stillValid).length,
        riskScore: Math.round(riskScore * 100) / 100,
        risk: riskScore > 0.7 ? 'high' :
              riskScore > 0.4 ? 'medium' : 'low'
      }
    };

    return {
      content: [{
        type: 'text',
        text: JSON.stringify(response, null, 2)
      }]
    };
  } catch (err) {
    return {
      content: [{ type: 'text', text: `Impact analysis failed: ${err}` }],
      isError: true
    };
  }
}
