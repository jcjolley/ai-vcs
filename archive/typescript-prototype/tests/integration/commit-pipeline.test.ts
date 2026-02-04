/**
 * Integration tests for the commit pipeline
 *
 * Tests the full flow from entity creation through commit validation.
 */

import { describe, it, expect, beforeAll, afterAll } from 'vitest';
import { mkdtemp, rm } from 'fs/promises';
import { join } from 'path';
import { tmpdir } from 'os';
import type { Storage } from '../../src/storage/lance.js';
import { initStorage, closeStorage } from '../../src/storage/lance.js';
import { commit, quickCommit, type CommitInput } from '../../src/transaction/commit.js';
import { getEntityByName, getEntityById, listEntities } from '../../src/storage/entities.js';
import { getLatestADR } from '../../src/storage/adrs.js';

describe('Commit Pipeline Integration', () => {
  let storage: Storage;
  let tempDir: string;

  beforeAll(async () => {
    tempDir = await mkdtemp(join(tmpdir(), 'aivcs-commit-'));
    storage = await initStorage({ basePath: tempDir });
  });

  afterAll(async () => {
    await closeStorage(storage);
    await rm(tempDir, { recursive: true, force: true });
  });

  it('should commit a simple function with AC only', async () => {
    const input: CommitInput = {
      entityName: 'utils.add',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'feature',
        acceptance_criteria: [
          'Returns sum of two numbers',
          'Handles negative numbers'
        ],
        context: 'Basic arithmetic utility'
      }
    };

    const result = await commit(storage, input, { skipTests: true });

    expect(result.success).toBe(true);
    expect(result.entity).toBeDefined();
    expect(result.entity?.name).toBe('utils.add');
    expect(result.entity?.state).toBe('DEFINED');
    expect(result.chain).toBeDefined();

    // Verify entity persisted
    const entity = await getEntityByName(storage, 'utils.add');
    expect(entity).toBeDefined();
    expect(entity?.state).toBe('DEFINED');

    // Verify ADR persisted
    const adr = await getLatestADR(storage, entity!.id);
    expect(adr).toBeDefined();
    expect(adr?.acceptance_criteria).toEqual([
      'Returns sum of two numbers',
      'Handles negative numbers'
    ]);
    expect(adr?.context).toBe('Basic arithmetic utility');
  });

  it('should commit with implementation source', async () => {
    const input: CommitInput = {
      entityName: 'utils.multiply',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'feature',
        acceptance_criteria: ['Returns product of two numbers']
      },
      implementationSource: `
        function multiply(a: number, b: number): number {
          return a * b;
        }
      `
    };

    const result = await commit(storage, input, { skipTests: true });

    expect(result.success).toBe(true);
    expect(result.entity?.state).toBe('IMPLEMENTED');
    expect(result.entity?.source).toContain('multiply');
  });

  it('should handle commit with test source', async () => {
    const input: CommitInput = {
      entityName: 'utils.subtract',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'feature',
        acceptance_criteria: [
          'Returns difference of two numbers',
          'Handles negative results'
        ]
      },
      testSource: `
        describe('subtract', () => {
          it('should return difference of two numbers', () => {
            expect(subtract(5, 3)).toBe(2);
          });

          it('should handle negative results', () => {
            expect(subtract(3, 5)).toBe(-2);
          });
        });
      `
    };

    const result = await commit(storage, input, { skipTests: true });

    expect(result.success).toBe(true);
    expect(result.entity?.state).toBe('SPECIFIED');
  });

  it('should reject bugfix without root_cause', async () => {
    const input: CommitInput = {
      entityName: 'utils.buggy',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'bugfix',
        acceptance_criteria: ['Fixes the bug']
        // Missing root_cause
      }
    };

    const result = await commit(storage, input, { skipTests: true });

    expect(result.success).toBe(false);
    expect(result.errors.some(e => e.includes('root_cause'))).toBe(true);
  });

  it('should accept bugfix with root_cause', async () => {
    const input: CommitInput = {
      entityName: 'utils.fixed',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'bugfix',
        acceptance_criteria: ['Does not crash on empty input'],
        root_cause: 'Missing null check'
      }
    };

    const result = await commit(storage, input, { skipTests: true });

    expect(result.success).toBe(true);
    expect(result.entity?.name).toBe('utils.fixed');
  });

  it('should quickCommit bypass validation', async () => {
    const result = await quickCommit(storage, {
      entityName: 'quick.test',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'test',
        acceptance_criteria: ['Test entity']
      }
    });

    expect(result.success).toBe(true);
    expect(result.entity?.name).toBe('quick.test');
  });

  it('should update existing entity on re-commit', async () => {
    // First commit
    const firstResult = await commit(storage, {
      entityName: 'utils.evolve',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'feature',
        acceptance_criteria: ['Initial version of the evolve function']
      }
    }, { skipTests: true });

    expect(firstResult.success).toBe(true);
    const firstEntity = await getEntityByName(storage, 'utils.evolve');
    expect(firstEntity?.state).toBe('DEFINED');

    // Second commit with implementation
    const secondResult = await commit(storage, {
      entityName: 'utils.evolve',
      adr: {
        entity_id: '',
        chain_id: '',
        type: 'feature',
        acceptance_criteria: ['Updated version returns number 2']
      },
      implementationSource: 'function evolve() { return 2; }'
    }, { skipTests: true });

    expect(secondResult.success).toBe(true);
    const secondEntity = await getEntityByName(storage, 'utils.evolve');
    expect(secondEntity?.id).toBe(firstEntity?.id); // Same entity
    expect(secondEntity?.state).toBe('IMPLEMENTED');
    expect(secondEntity?.source).toContain('evolve');
  });

  it('should track all created entities', async () => {
    const allEntities = await listEntities(storage);

    // Should have entities from previous tests
    const names = allEntities.map(e => e.name);
    expect(names).toContain('utils.add');
    expect(names).toContain('utils.multiply');
    expect(names).toContain('utils.subtract');
    expect(names).toContain('utils.evolve');
  });
});
