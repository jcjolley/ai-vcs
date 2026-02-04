/**
 * Commit Pipeline
 *
 * High-level API for the commit pipeline:
 * DEFINE → SPECIFY → IMPLEMENT → COMMITTED
 *
 * Provides a streamlined interface for common commit scenarios.
 */

import type { Storage } from '../storage/lance.js';
import type { ADRInput, EntityInput, Entity, RelationshipType } from '../types/index.js';
import type { TransactionContext, TransactionResult } from './manager.js';
import { ErrorCodes, type AIVCSError } from '../types/index.js';
import { generateId } from '../utils/index.js';
import {
  startTransaction,
  addADRToTransaction,
  addEntityToTransaction,
  addRelationshipToTransaction,
  transitionToSpecify,
  transitionToImplement,
  commitTransaction,
  abortTransaction
} from './manager.js';
import { validateCommit, type CommitInput as ValidatorCommitInput } from '../validator/pipeline.js';
import { parseTypeScript, extractDataFlow } from '../parser/index.js';
import { generateEmbedding } from '../parser/embedding.js';
import { updateEntity } from '../storage/entities.js';
import { updateADREntityId } from '../storage/adrs.js';
import { createTypeNode } from '../storage/types.js';

export interface CommitInput {
  /** Entity name */
  entityName: string;

  /** ADR with acceptance criteria */
  adr: ADRInput;

  /** Test source code */
  testSource?: string;

  /** test_proves mapping (test names to AC indices) */
  testProves?: string[];

  /** Implementation source code */
  implementationSource?: string;

  /** Entity kind */
  kind?: EntityInput['kind'];

  /** Parent entity name */
  parentName?: string;

  /** File path override */
  filePath?: string;
}

export interface CommitResult extends TransactionResult {
  entity?: Entity;
  validationErrors?: string[];
  validationWarnings?: string[];
}

/**
 * Full commit pipeline
 *
 * Validates and commits an entity with ADR, tests, and implementation
 */
export async function commit(
  storage: Storage,
  input: CommitInput,
  options: { skipTests?: boolean; cwd?: string } = {}
): Promise<CommitResult> {
  // Start transaction
  let ctx = await startTransaction(storage, {
    name: `Commit: ${input.entityName}`
  });

  try {
    // Validate input
    const validatorInput: ValidatorCommitInput = {
      entityName: input.entityName,
      adr: input.adr,
      testSource: input.testSource,
      testProves: input.testProves,
      implementationSource: input.implementationSource
    };

    const validation = await validateCommit(storage, validatorInput, {
      skipTests: options.skipTests,
      cwd: options.cwd
    });

    if (!validation.valid) {
      await abortTransaction(storage, ctx, `Validation failed at ${validation.stage}`);

      return {
        success: false,
        chain: ctx.chain,
        entities: [],
        errors: validation.errors,
        validationErrors: validation.errors,
        validationWarnings: validation.warnings
      };
    }

    // DEFINE phase - Add ADR
    ctx = await addADRToTransaction(storage, ctx, input.adr);

    // Add entity
    const entityInput: EntityInput = {
      name: input.entityName,
      kind: input.kind ?? inferEntityKind(input.implementationSource),
      source: input.implementationSource,
      file_path: input.filePath
    };

    const { ctx: ctxWithEntity, entity } = await addEntityToTransaction(
      storage,
      ctx,
      entityInput
    );
    ctx = ctxWithEntity;

    // Link ADR to entity - update entity_id in ADR
    if (ctx.createdADR) {
      await updateADREntityId(storage, ctx.createdADR, entity.id);
    }

    // Generate embedding for entity
    if (input.implementationSource) {
      const embedding = await generateEmbedding(input.implementationSource);
      await updateEntity(storage, entity.id, { embedding });
    }

    // Add test entity if provided
    if (input.testSource) {
      const testEntity: EntityInput = {
        name: `${input.entityName}.test`,
        kind: 'test',
        source: input.testSource
      };

      const { ctx: ctxWithTest, entity: testEnt } = await addEntityToTransaction(
        storage,
        ctx,
        testEntity
      );
      ctx = ctxWithTest;

      // Add tested_by relationship
      await addRelationshipToTransaction(storage, ctx, {
        from_id: entity.id,
        to_id: testEnt.id,
        type: 'tested_by'
      });
    }

    // Extract and add type relationships
    if (input.implementationSource) {
      await extractAndAddRelationships(storage, ctx, entity, input.implementationSource);
    }

    // Transition to SPECIFY
    ctx = await transitionToSpecify(storage, ctx);

    // Transition to IMPLEMENT
    // Use provided testProves, or auto-generate from AC if not provided
    const testProves = input.testProves ?? input.adr.acceptance_criteria;
    ctx = await transitionToImplement(storage, ctx, testProves);

    // Commit
    const result = await commitTransaction(storage, ctx);

    // Update entity state based on what was provided
    let finalState: 'DEFINED' | 'SPECIFIED' | 'IMPLEMENTED' = 'DEFINED';
    if (input.implementationSource) {
      finalState = 'IMPLEMENTED';
    } else if (input.testSource) {
      finalState = 'SPECIFIED';
    }

    // Update entity state
    const updatedEntity = await updateEntity(storage, entity.id, { state: finalState });

    return {
      ...result,
      entity: updatedEntity,
      validationWarnings: validation.warnings
    };
  } catch (err) {
    // Rollback on error
    let errorMessage: string;
    if (err instanceof Error) {
      errorMessage = err.message;
    } else if (typeof err === 'object' && err !== null) {
      errorMessage = JSON.stringify(err);
    } else {
      errorMessage = String(err);
    }
    await abortTransaction(storage, ctx, `Error: ${errorMessage}`);

    return {
      success: false,
      chain: ctx.chain,
      entities: [],
      errors: [`Commit failed: ${errorMessage}`]
    };
  }
}

/**
 * Quick commit input - accepts same format as regular commit
 */
export interface QuickCommitInput {
  entityName: string;
  kind?: EntityInput['kind'];
  adr?: ADRInput;
  implementationSource?: string;
  testSource?: string;
}

/**
 * Quick commit - minimal validation, for internal/trusted operations
 */
export async function quickCommit(
  storage: Storage,
  input: QuickCommitInput
): Promise<CommitResult> {
  let ctx = await startTransaction(storage, {
    name: `Quick commit: ${input.entityName}`
  });

  try {
    // Generate placeholder IDs for ADR
    const entityPlaceholderId = generateId('entity');
    const chainId = ctx.chain.id;

    // Extract acceptance criteria from ADR or generate default
    const acceptance_criteria = input.adr?.acceptance_criteria ??
      [`${input.entityName} exists and is valid`];

    // Add minimal ADR
    const adr: ADRInput = {
      entity_id: entityPlaceholderId,
      chain_id: chainId,
      type: input.adr?.type ?? 'feature',
      acceptance_criteria,
      context: input.adr?.context ?? `Auto-generated for ${input.entityName}`
    };

    ctx = await addADRToTransaction(storage, ctx, adr);

    // Determine source code
    const source = input.implementationSource;

    // Add entity
    const { ctx: ctxWithEntity, entity } = await addEntityToTransaction(storage, ctx, {
      name: input.entityName,
      kind: input.kind ?? inferEntityKind(source),
      source
    });
    ctx = ctxWithEntity;

    // Link ADR to entity - update entity_id in ADR
    if (ctx.createdADR) {
      await updateADREntityId(storage, ctx.createdADR, entity.id);
    }

    // Generate embedding if source exists
    if (source) {
      const embedding = await generateEmbedding(source);
      await updateEntity(storage, entity.id, { embedding });
    }

    // Add test entity if provided
    if (input.testSource) {
      const testEntity: EntityInput = {
        name: `${input.entityName}.test`,
        kind: 'test',
        source: input.testSource
      };

      const { ctx: ctxWithTest, entity: testEnt } = await addEntityToTransaction(
        storage,
        ctx,
        testEntity
      );
      ctx = ctxWithTest;

      // Add tested_by relationship
      await addRelationshipToTransaction(storage, ctx, {
        from_id: entity.id,
        to_id: testEnt.id,
        type: 'tested_by'
      });
    }

    // Skip SPECIFY/IMPLEMENT phases for quick commit
    // Transition directly to SPECIFY then IMPLEMENT with auto-generated test_proves
    // Skip validation since quickCommit is for internal/trusted operations
    ctx = await transitionToSpecify(storage, ctx);
    ctx = await transitionToImplement(storage, ctx, acceptance_criteria, { skipValidation: true });

    // Commit
    const result = await commitTransaction(storage, ctx);

    // Update entity state based on what was provided
    let finalState: 'DEFINED' | 'SPECIFIED' | 'IMPLEMENTED' = 'DEFINED';
    if (input.implementationSource) {
      finalState = 'IMPLEMENTED';
    } else if (input.testSource) {
      finalState = 'SPECIFIED';
    }

    // Update entity state
    const updatedEntity = await updateEntity(storage, entity.id, { state: finalState });

    return {
      ...result,
      entity: updatedEntity
    };
  } catch (err) {
    let errorMessage: string;
    if (err instanceof Error) {
      errorMessage = err.message;
    } else if (typeof err === 'object' && err !== null) {
      errorMessage = JSON.stringify(err);
    } else {
      errorMessage = String(err);
    }
    await abortTransaction(storage, ctx, `Error: ${errorMessage}`);

    return {
      success: false,
      chain: ctx.chain,
      entities: [],
      errors: [`Quick commit failed: ${errorMessage}`]
    };
  }
}

/**
 * Infer entity kind from source code
 */
function inferEntityKind(source?: string): EntityInput['kind'] {
  if (!source) return 'function';

  // Simple heuristics
  if (/^\s*export\s+class\s+/m.test(source) || /^\s*class\s+/m.test(source)) {
    return 'class';
  }
  if (/^\s*export\s+type\s+/m.test(source) || /^\s*type\s+/m.test(source)) {
    return 'type';
  }
  if (/^\s*export\s+interface\s+/m.test(source) || /^\s*interface\s+/m.test(source)) {
    return 'type';
  }
  if (/^\s*export\s+enum\s+/m.test(source) || /^\s*enum\s+/m.test(source)) {
    return 'type';
  }
  if (/describe\s*\(|it\s*\(|test\s*\(/m.test(source)) {
    return 'test';
  }

  return 'function';
}

/**
 * Extract type relationships from source and add to transaction
 */
async function extractAndAddRelationships(
  storage: Storage,
  ctx: TransactionContext,
  entity: Entity,
  source: string
): Promise<void> {
  try {
    const parseResult = parseTypeScript(source);
    const dataFlow = extractDataFlow(parseResult);

    // Create type nodes first (required before creating relationships)
    for (const type of dataFlow.types) {
      await createTypeNode(storage, type);
    }

    // Process relationships from extraction result
    for (const rel of dataFlow.relationships) {
      // Replace empty from_id with entity.id for entity-to-type relationships
      const fromId = rel.from_id || entity.id;

      await addRelationshipToTransaction(storage, ctx, {
        from_id: fromId,
        to_id: rel.to_id,
        type: rel.type as RelationshipType,
        metadata: rel.metadata
      });
    }
  } catch (err) {
    // Don't fail the commit if relationship extraction fails
    console.warn(`Failed to extract relationships: ${err}`);
  }
}

/**
 * Batch commit multiple entities
 */
export async function batchCommit(
  storage: Storage,
  inputs: CommitInput[],
  options: { skipTests?: boolean; cwd?: string; stopOnError?: boolean } = {}
): Promise<{
  results: CommitResult[];
  successCount: number;
  failureCount: number;
}> {
  const results: CommitResult[] = [];
  let successCount = 0;
  let failureCount = 0;

  for (const input of inputs) {
    const result = await commit(storage, input, options);
    results.push(result);

    if (result.success) {
      successCount++;
    } else {
      failureCount++;

      if (options.stopOnError) {
        break;
      }
    }
  }

  return {
    results,
    successCount,
    failureCount
  };
}
