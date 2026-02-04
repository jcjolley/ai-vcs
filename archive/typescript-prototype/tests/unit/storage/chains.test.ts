import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { mkdtempSync, rmSync } from 'fs';
import { join } from 'path';
import { tmpdir } from 'os';
import {
  initStorage,
  closeStorage,
  type Storage
} from '../../../src/storage/lance.js';
import {
  createChain,
  getChainById,
  updateChain,
  transitionChainPhase,
  addEntityToChain,
  commitChain,
  abandonChain,
  listChains,
  getActiveChains,
  checkChainConflicts
} from '../../../src/storage/chains.js';

describe('Chain Storage', () => {
  let storage: Storage;
  let tempDir: string;

  beforeEach(async () => {
    tempDir = mkdtempSync(join(tmpdir(), 'aivcs-test-'));
    storage = await initStorage({ basePath: tempDir });
  });

  afterEach(async () => {
    await closeStorage(storage);
    rmSync(tempDir, { recursive: true, force: true });
  });

  describe('createChain', () => {
    it('should create a transaction chain', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Add login function'
      });

      expect(chain.id).toMatch(/^tx_/);
      expect(chain.type).toBe('transaction');
      expect(chain.name).toBe('Add login function');
      expect(chain.phase).toBe('DEFINE');
      expect(chain.entities_touched).toEqual([]);
      expect(chain.types_touched).toEqual([]);
      expect(chain.adr_id).toBeNull();
      expect(chain.started_at).toBeGreaterThan(0);
      expect(chain.committed_at).toBeNull();
      expect(chain.base_version).toBeGreaterThan(0);
    });
  });

  describe('getChainById', () => {
    it('should retrieve a chain by ID', async () => {
      const created = await createChain(storage, {
        type: 'transaction',
        name: 'Test chain'
      });

      const retrieved = await getChainById(storage, created.id);

      expect(retrieved).not.toBeNull();
      expect(retrieved!.id).toBe(created.id);
      expect(retrieved!.name).toBe('Test chain');
    });

    it('should return null for non-existent ID', async () => {
      const result = await getChainById(storage, 'tx_nonexistent123456789012');
      expect(result).toBeNull();
    });
  });

  describe('transitionChainPhase', () => {
    it('should transition from DEFINE to SPECIFY', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      const updated = await transitionChainPhase(storage, chain.id, 'SPECIFY');
      expect(updated.phase).toBe('SPECIFY');
    });

    it('should transition through full pipeline', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      await transitionChainPhase(storage, chain.id, 'SPECIFY');
      await transitionChainPhase(storage, chain.id, 'IMPLEMENT');
      const final = await transitionChainPhase(storage, chain.id, 'COMMITTED');

      expect(final.phase).toBe('COMMITTED');
      expect(final.committed_at).toBeGreaterThan(0);
    });

    it('should reject invalid transitions', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      // Cannot skip SPECIFY
      await expect(
        transitionChainPhase(storage, chain.id, 'IMPLEMENT')
      ).rejects.toMatchObject({
        code: 'INVALID_STATE_TRANSITION'
      });
    });

    it('should allow transition to ABANDONED from any active phase', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      const abandoned = await transitionChainPhase(storage, chain.id, 'ABANDONED');
      expect(abandoned.phase).toBe('ABANDONED');
    });
  });

  describe('addEntityToChain', () => {
    it('should add entity to touched list', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      const updated = await addEntityToChain(
        storage,
        chain.id,
        'ent_entity1234567890123456'
      );

      expect(updated.entities_touched).toContain('ent_entity1234567890123456');
    });

    it('should not duplicate entities', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      await addEntityToChain(storage, chain.id, 'ent_entity1234567890123456');
      const updated = await addEntityToChain(
        storage,
        chain.id,
        'ent_entity1234567890123456'
      );

      expect(updated.entities_touched).toHaveLength(1);
    });

    it('should reject adding to committed chain', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      await transitionChainPhase(storage, chain.id, 'SPECIFY');
      await transitionChainPhase(storage, chain.id, 'IMPLEMENT');
      await transitionChainPhase(storage, chain.id, 'COMMITTED');

      await expect(
        addEntityToChain(storage, chain.id, 'ent_entity1234567890123456')
      ).rejects.toMatchObject({
        code: 'INVALID_STATE_TRANSITION'
      });
    });
  });

  describe('commitChain and abandonChain', () => {
    it('commitChain should set phase to COMMITTED', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      await transitionChainPhase(storage, chain.id, 'SPECIFY');
      await transitionChainPhase(storage, chain.id, 'IMPLEMENT');

      const committed = await commitChain(storage, chain.id);
      expect(committed.phase).toBe('COMMITTED');
    });

    it('abandonChain should set phase to ABANDONED', async () => {
      const chain = await createChain(storage, {
        type: 'transaction',
        name: 'Test'
      });

      const abandoned = await abandonChain(storage, chain.id);
      expect(abandoned.phase).toBe('ABANDONED');
    });
  });

  describe('listChains', () => {
    beforeEach(async () => {
      const chain1 = await createChain(storage, { type: 'transaction', name: 'TX1' });
      const chain2 = await createChain(storage, { type: 'transaction', name: 'TX2' });
      const chain3 = await createChain(storage, { type: 'propagation', name: 'Prop1' });

      await transitionChainPhase(storage, chain1.id, 'SPECIFY');
      await transitionChainPhase(storage, chain2.id, 'SPECIFY');
      await transitionChainPhase(storage, chain2.id, 'IMPLEMENT');
      await transitionChainPhase(storage, chain2.id, 'COMMITTED');
    });

    it('should list all chains', async () => {
      const chains = await listChains(storage);
      expect(chains).toHaveLength(3);
    });

    it('should filter by type', async () => {
      const transactions = await listChains(storage, { type: 'transaction' });
      expect(transactions).toHaveLength(2);

      const propagations = await listChains(storage, { type: 'propagation' });
      expect(propagations).toHaveLength(1);
    });

    it('should filter by phase', async () => {
      const committed = await listChains(storage, { phase: 'COMMITTED' });
      expect(committed).toHaveLength(1);

      const active = await listChains(storage, {
        phase: ['DEFINE', 'SPECIFY', 'IMPLEMENT']
      });
      expect(active).toHaveLength(2);
    });
  });

  describe('getActiveChains', () => {
    it('should return only non-terminal chains', async () => {
      const chain1 = await createChain(storage, { type: 'transaction', name: 'Active' });
      const chain2 = await createChain(storage, { type: 'transaction', name: 'Committed' });
      const chain3 = await createChain(storage, { type: 'transaction', name: 'Abandoned' });

      await transitionChainPhase(storage, chain2.id, 'SPECIFY');
      await transitionChainPhase(storage, chain2.id, 'IMPLEMENT');
      await transitionChainPhase(storage, chain2.id, 'COMMITTED');

      await transitionChainPhase(storage, chain3.id, 'ABANDONED');

      const active = await getActiveChains(storage);
      expect(active).toHaveLength(1);
      expect(active[0].id).toBe(chain1.id);
    });
  });

  describe('checkChainConflicts', () => {
    it('should detect conflicting chains', async () => {
      const chain1 = await createChain(storage, { type: 'transaction', name: 'TX1' });
      const chain2 = await createChain(storage, { type: 'transaction', name: 'TX2' });

      await addEntityToChain(storage, chain1.id, 'ent_shared1234567890123456');
      await addEntityToChain(storage, chain2.id, 'ent_shared1234567890123456');

      const conflicts = await checkChainConflicts(storage, chain1.id);

      expect(conflicts.hasConflicts).toBe(true);
      expect(conflicts.conflictingEntities).toContain('ent_shared1234567890123456');
    });

    it('should not report conflicts with itself', async () => {
      const chain = await createChain(storage, { type: 'transaction', name: 'TX1' });
      await addEntityToChain(storage, chain.id, 'ent_entity1234567890123456');

      const conflicts = await checkChainConflicts(storage, chain.id);

      expect(conflicts.hasConflicts).toBe(false);
    });

    it('should not report conflicts with committed chains', async () => {
      const chain1 = await createChain(storage, { type: 'transaction', name: 'TX1' });
      const chain2 = await createChain(storage, { type: 'transaction', name: 'TX2' });

      await addEntityToChain(storage, chain1.id, 'ent_shared1234567890123456');
      await addEntityToChain(storage, chain2.id, 'ent_shared1234567890123456');

      await transitionChainPhase(storage, chain2.id, 'SPECIFY');
      await transitionChainPhase(storage, chain2.id, 'IMPLEMENT');
      await transitionChainPhase(storage, chain2.id, 'COMMITTED');

      const conflicts = await checkChainConflicts(storage, chain1.id);

      expect(conflicts.hasConflicts).toBe(false);
    });
  });
});
