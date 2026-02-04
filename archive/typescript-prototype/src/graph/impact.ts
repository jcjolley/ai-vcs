/**
 * Impact Analysis - whatIf algorithm
 *
 * Analyzes the impact of proposed changes:
 * - Contract changes (parameters, return types, throws)
 * - Affected entities via graph traversal
 * - Breaking change detection
 * - Auto-fixable classification
 */

import type { Storage } from '../storage/lance.js';
import type {
  Entity,
  Relationship,
  RelationshipType
} from '../types/index.js';
import {
  getEntityById,
  getEntityByName
} from '../storage/entities.js';
import {
  getOutgoingRelationships,
  getIncomingRelationships
} from '../storage/relationships.js';
import { parseTypeScript, extractDataFlow } from '../parser/index.js';
import { getEntityDataFlow, getCallers, getTests } from './engine.js';

export interface ContractChange {
  type: 'consumes_added' | 'consumes_removed' | 'consumes_modified' |
        'produces_changed' | 'throws_added' | 'throws_removed';
  details: {
    from?: { label?: string; type: string; optional?: boolean };
    to?: { label?: string; type: string; optional?: boolean };
  };
  breaking: boolean;
}

export interface AffectedEntity {
  entityId: string;
  entityName: string;
  depth: number;
  reason: string;
  changeRequired: 'breaking' | 'non-breaking' | 'unknown';
  autoFixable: boolean;
  suggestedFix?: string;
}

export interface TestImplication {
  testId: string;
  testName: string;
  stillValid: boolean;
  reason?: string;
}

export interface BreakingChange {
  severity: 'error' | 'warning';
  description: string;
  affectedCount: number;
}

export interface WhatIfResult {
  analysisSummary: string;
  contractChanges: ContractChange[];
  affectedEntities: AffectedEntity[];
  testImplications: TestImplication[];
  breakingChanges: BreakingChange[];
  suggestions: string[];
}

export interface WhatIfOptions {
  /** Include transitive dependencies */
  includeTransitive?: boolean;

  /** Maximum depth for transitive analysis (default: 3, max: 10) */
  includeTransitiveDepth?: number;
}

/**
 * Analyze impact of proposed changes to an entity
 */
export async function whatIf(
  storage: Storage,
  entityNameOrId: string,
  proposedSource: string,
  options: WhatIfOptions = {}
): Promise<WhatIfResult> {
  const depth = Math.min(options.includeTransitiveDepth ?? 3, 10);

  // Get current entity
  let entity = await getEntityById(storage, entityNameOrId);
  if (!entity) {
    entity = await getEntityByName(storage, entityNameOrId);
  }
  if (!entity) {
    return {
      analysisSummary: `Entity not found: ${entityNameOrId}`,
      contractChanges: [],
      affectedEntities: [],
      testImplications: [],
      breakingChanges: [],
      suggestions: ['Verify entity name or ID']
    };
  }

  // Get current data flow
  const currentDataFlow = await getEntityDataFlow(storage, entity.id);

  // Parse proposed source and extract data flow
  const parseResult = parseTypeScript(proposedSource);
  if (parseResult.entities.length === 0) {
    return {
      analysisSummary: 'Could not parse proposed source',
      contractChanges: [],
      affectedEntities: [],
      testImplications: [],
      breakingChanges: [],
      suggestions: ['Verify source code syntax']
    };
  }

  const extractionResult = extractDataFlow(parseResult);
  const proposedSignature = parseResult.entities[0].signature;

  // Compute contract changes
  const contractChanges = computeContractChanges(
    currentDataFlow,
    proposedSignature
  );

  // Find affected entities
  const affectedEntities = await findAffectedEntities(
    storage,
    entity.id,
    contractChanges,
    depth
  );

  // Check test implications
  const testImplications = await checkTestImplications(
    storage,
    entity.id,
    contractChanges
  );

  // Summarize breaking changes
  const breakingChanges = summarizeBreakingChanges(contractChanges, affectedEntities);

  // Generate suggestions
  const suggestions = generateSuggestions(contractChanges, affectedEntities);

  // Create summary
  const analysisSummary = createSummary(
    entity,
    contractChanges,
    affectedEntities,
    breakingChanges
  );

  return {
    analysisSummary,
    contractChanges,
    affectedEntities,
    testImplications,
    breakingChanges,
    suggestions
  };
}

/**
 * Compute contract changes between current and proposed
 */
function computeContractChanges(
  current: { consumes: any[]; produces: any; throws: any[] },
  proposed?: { parameters: any[]; returnType: string | null; throws: string[] }
): ContractChange[] {
  const changes: ContractChange[] = [];

  if (!proposed) return changes;

  // Build maps for comparison
  const currentParams = new Map(
    current.consumes.map(c => [c.label || `param_${c.index}`, c])
  );
  const proposedParams = new Map(
    proposed.parameters.map(p => [p.name, p])
  );

  // Check for added parameters
  for (const [name, param] of proposedParams) {
    if (!currentParams.has(name)) {
      changes.push({
        type: 'consumes_added',
        details: {
          to: {
            label: name,
            type: param.type,
            optional: param.optional
          }
        },
        breaking: !param.optional
      });
    }
  }

  // Check for removed parameters
  for (const [label, param] of currentParams) {
    if (!proposedParams.has(label)) {
      changes.push({
        type: 'consumes_removed',
        details: {
          from: {
            label,
            type: param.typeId,
            optional: param.optional
          }
        },
        breaking: true
      });
    }
  }

  // Check for modified parameters
  for (const [name, proposedParam] of proposedParams) {
    const currentParam = currentParams.get(name);
    if (currentParam) {
      const typeChanged = currentParam.typeId !== `ts:${proposedParam.type}` &&
                         currentParam.typeId !== proposedParam.type;
      const optionalChanged = currentParam.optional !== proposedParam.optional;

      if (typeChanged || optionalChanged) {
        const breaking = optionalChanged && currentParam.optional && !proposedParam.optional;

        changes.push({
          type: 'consumes_modified',
          details: {
            from: {
              label: name,
              type: currentParam.typeId,
              optional: currentParam.optional
            },
            to: {
              label: name,
              type: proposedParam.type,
              optional: proposedParam.optional
            }
          },
          breaking
        });
      }
    }
  }

  // Check return type change
  if (proposed.returnType) {
    const currentReturnType = current.produces?.typeId;
    if (currentReturnType && currentReturnType !== proposed.returnType &&
        currentReturnType !== `ts:${proposed.returnType}`) {
      changes.push({
        type: 'produces_changed',
        details: {
          from: { type: currentReturnType },
          to: { type: proposed.returnType }
        },
        breaking: true
      });
    }
  }

  // Check throws changes
  const currentThrows = new Set(current.throws.map(t => t.typeId));
  const proposedThrows = new Set(proposed.throws);

  for (const throwType of proposedThrows) {
    if (!currentThrows.has(throwType) && !currentThrows.has(`ts:${throwType}`)) {
      changes.push({
        type: 'throws_added',
        details: {
          to: { type: throwType }
        },
        breaking: false  // New exceptions don't break callers by default
      });
    }
  }

  for (const throwType of currentThrows) {
    const plainType = throwType.replace(/^ts:/, '');
    if (!proposedThrows.has(throwType) && !proposedThrows.has(plainType)) {
      changes.push({
        type: 'throws_removed',
        details: {
          from: { type: throwType }
        },
        breaking: false
      });
    }
  }

  return changes;
}

/**
 * Find entities affected by contract changes
 */
async function findAffectedEntities(
  storage: Storage,
  entityId: string,
  contractChanges: ContractChange[],
  maxDepth: number
): Promise<AffectedEntity[]> {
  const affected: AffectedEntity[] = [];
  const hasBreakingChanges = contractChanges.some(c => c.breaking);

  // Get callers
  const callers = await getCallers(storage, entityId, maxDepth);

  for (const caller of callers) {
    if (!caller.entity) continue;

    const reason = determineAffectedReason(contractChanges);
    const autoFixable = classifyAutoFixable(contractChanges, caller);

    affected.push({
      entityId: caller.entityId,
      entityName: caller.entity.name,
      depth: caller.depth,
      reason,
      changeRequired: hasBreakingChanges ? 'breaking' : 'non-breaking',
      autoFixable,
      suggestedFix: autoFixable ? suggestFix(contractChanges) : undefined
    });
  }

  return affected;
}

/**
 * Determine why an entity is affected
 */
function determineAffectedReason(changes: ContractChange[]): string {
  const reasons: string[] = [];

  for (const change of changes) {
    switch (change.type) {
      case 'consumes_added':
        if (change.breaking) {
          reasons.push(`New required parameter: ${change.details.to?.label}`);
        } else {
          reasons.push(`New optional parameter: ${change.details.to?.label}`);
        }
        break;
      case 'consumes_removed':
        reasons.push(`Removed parameter: ${change.details.from?.label}`);
        break;
      case 'consumes_modified':
        reasons.push(`Modified parameter: ${change.details.from?.label}`);
        break;
      case 'produces_changed':
        reasons.push('Return type changed');
        break;
      case 'throws_added':
        reasons.push(`New exception: ${change.details.to?.type}`);
        break;
    }
  }

  return reasons.join('; ') || 'Transitive dependency';
}

/**
 * Classify if change is auto-fixable
 *
 * Auto-fixable when:
 * - New optional param added (callers unchanged)
 * - Param type widened (subtype → supertype)
 * - New exception that caller already catches
 * - Entity is pure pass-through
 */
function classifyAutoFixable(
  changes: ContractChange[],
  caller: { entity?: Entity }
): boolean {
  // If all changes are non-breaking, likely auto-fixable
  const allNonBreaking = changes.every(c => !c.breaking);
  if (allNonBreaking) return true;

  // New optional params are auto-fixable
  const onlyOptionalAdded = changes.every(c =>
    c.type === 'consumes_added' && !c.breaking
  );
  if (onlyOptionalAdded) return true;

  // More sophisticated analysis would check:
  // - If caller passes args through unchanged
  // - If type changes are compatible
  // For MVP, default to manual
  return false;
}

/**
 * Suggest a fix for the change
 */
function suggestFix(changes: ContractChange[]): string {
  for (const change of changes) {
    if (change.type === 'consumes_added' && !change.breaking) {
      return `New optional parameter "${change.details.to?.label}" can be left undefined`;
    }
  }
  return 'Review and update call sites';
}

/**
 * Check implications for tests
 */
async function checkTestImplications(
  storage: Storage,
  entityId: string,
  changes: ContractChange[]
): Promise<TestImplication[]> {
  const implications: TestImplication[] = [];
  const tests = await getTests(storage, entityId);

  for (const test of tests) {
    if (!test.entity) continue;

    // Check if test is still valid
    const stillValid = !changes.some(c => c.breaking);
    const reason = stillValid
      ? undefined
      : 'Test may need updates due to breaking changes';

    implications.push({
      testId: test.entityId,
      testName: test.entity.name,
      stillValid,
      reason
    });
  }

  return implications;
}

/**
 * Summarize breaking changes
 */
function summarizeBreakingChanges(
  changes: ContractChange[],
  affected: AffectedEntity[]
): BreakingChange[] {
  const breaking: BreakingChange[] = [];

  const breakingChanges = changes.filter(c => c.breaking);
  if (breakingChanges.length === 0) return [];

  // Group by change type
  const byType = new Map<string, ContractChange[]>();
  for (const change of breakingChanges) {
    const key = change.type;
    if (!byType.has(key)) byType.set(key, []);
    byType.get(key)!.push(change);
  }

  for (const [type, typeChanges] of byType) {
    let description: string;
    switch (type) {
      case 'consumes_added':
        description = `New required parameter(s): ${typeChanges.map(c => c.details.to?.label).join(', ')}`;
        break;
      case 'consumes_removed':
        description = `Removed parameter(s): ${typeChanges.map(c => c.details.from?.label).join(', ')}`;
        break;
      case 'consumes_modified':
        description = `Modified parameter type: ${typeChanges.map(c => c.details.from?.label).join(', ')}`;
        break;
      case 'produces_changed':
        description = `Return type changed from ${typeChanges[0].details.from?.type} to ${typeChanges[0].details.to?.type}`;
        break;
      default:
        description = `${type}: ${typeChanges.length} change(s)`;
    }

    breaking.push({
      severity: 'error',
      description,
      affectedCount: affected.filter(a => a.changeRequired === 'breaking').length
    });
  }

  return breaking;
}

/**
 * Generate suggestions for handling changes
 */
function generateSuggestions(
  changes: ContractChange[],
  affected: AffectedEntity[]
): string[] {
  const suggestions: string[] = [];

  const breakingCount = affected.filter(a => a.changeRequired === 'breaking').length;
  const autoFixableCount = affected.filter(a => a.autoFixable).length;

  if (breakingCount > 0) {
    suggestions.push(`${breakingCount} caller(s) will need updates`);
  }

  if (autoFixableCount > 0 && autoFixableCount < affected.length) {
    suggestions.push(`${autoFixableCount} of ${affected.length} affected entities can be auto-fixed`);
  }

  // Specific suggestions
  for (const change of changes) {
    if (change.type === 'consumes_added' && change.breaking) {
      suggestions.push(
        `Consider making "${change.details.to?.label}" optional with a default value`
      );
    }
    if (change.type === 'produces_changed') {
      suggestions.push(
        'Consider using a wrapper type or version namespace for backward compatibility'
      );
    }
  }

  return suggestions;
}

/**
 * Create human-readable summary
 */
function createSummary(
  entity: Entity,
  changes: ContractChange[],
  affected: AffectedEntity[],
  breaking: BreakingChange[]
): string {
  if (changes.length === 0) {
    return 'No contract changes detected';
  }

  const parts: string[] = [];

  if (breaking.length > 0) {
    const affectedCount = affected.filter(a => a.changeRequired === 'breaking').length;
    parts.push(`${breaking.length} breaking change(s)`);
    if (affectedCount > 0) {
      parts.push(`${affectedCount} caller(s) affected`);
    }
  } else {
    parts.push('Non-breaking changes only');
  }

  return parts.join('. ') + '.';
}
