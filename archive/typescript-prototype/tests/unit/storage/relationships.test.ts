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
  createRelationship,
  getRelationship,
  deleteRelationship,
  getOutgoingRelationships,
  getIncomingRelationships,
  deleteEntityRelationships,
  getTypeConsumers,
  getTypeProducers,
  getCallers,
  replaceOutgoingRelationships
} from '../../../src/storage/relationships.js';

describe('Relationship Storage', () => {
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

  describe('createRelationship', () => {
    it('should create a basic relationship', async () => {
      const rel = await createRelationship(storage, {
        from_id: 'ent_caller1234567890123456',
        to_id: 'ent_callee1234567890123456',
        type: 'calls'
      });

      expect(rel.from_id).toBe('ent_caller1234567890123456');
      expect(rel.to_id).toBe('ent_callee1234567890123456');
      expect(rel.type).toBe('calls');
      expect(rel.metadata).toEqual({});
    });

    it('should create a relationship with metadata', async () => {
      const rel = await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_Credentials12345678901',
        type: 'consumes',
        metadata: {
          label: 'credentials',
          index: 0,
          optional: false
        }
      });

      expect(rel.metadata.label).toBe('credentials');
      expect(rel.metadata.index).toBe(0);
      expect(rel.metadata.optional).toBe(false);
    });

    it('should update existing relationship metadata', async () => {
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_Credentials12345678901',
        type: 'consumes',
        metadata: { index: 0 }
      });

      const updated = await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_Credentials12345678901',
        type: 'consumes',
        metadata: { label: 'creds' }
      });

      expect(updated.metadata.index).toBe(0);
      expect(updated.metadata.label).toBe('creds');
    });
  });

  describe('getRelationship', () => {
    it('should retrieve an existing relationship', async () => {
      await createRelationship(storage, {
        from_id: 'ent_a12345678901234567890',
        to_id: 'ent_b12345678901234567890',
        type: 'calls'
      });

      const rel = await getRelationship(
        storage,
        'ent_a12345678901234567890',
        'ent_b12345678901234567890',
        'calls'
      );

      expect(rel).not.toBeNull();
      expect(rel!.type).toBe('calls');
    });

    it('should return null for non-existent relationship', async () => {
      const rel = await getRelationship(
        storage,
        'ent_nonexistent12345678901',
        'ent_nonexistent12345678902',
        'calls'
      );

      expect(rel).toBeNull();
    });
  });

  describe('deleteRelationship', () => {
    it('should delete a relationship', async () => {
      await createRelationship(storage, {
        from_id: 'ent_a12345678901234567890',
        to_id: 'ent_b12345678901234567890',
        type: 'calls'
      });

      const deleted = await deleteRelationship(
        storage,
        'ent_a12345678901234567890',
        'ent_b12345678901234567890',
        'calls'
      );

      expect(deleted).toBe(true);

      const rel = await getRelationship(
        storage,
        'ent_a12345678901234567890',
        'ent_b12345678901234567890',
        'calls'
      );
      expect(rel).toBeNull();
    });

    it('should return false for non-existent relationship', async () => {
      const deleted = await deleteRelationship(
        storage,
        'ent_nonexistent12345678901',
        'ent_nonexistent12345678902',
        'calls'
      );

      expect(deleted).toBe(false);
    });
  });

  describe('getOutgoingRelationships', () => {
    beforeEach(async () => {
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_A1234567890123456789',
        type: 'consumes'
      });
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_B1234567890123456789',
        type: 'produces'
      });
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'ent_other1234567890123456',
        type: 'calls'
      });
    });

    it('should get all outgoing relationships', async () => {
      const rels = await getOutgoingRelationships(
        storage,
        'ent_func12345678901234567'
      );

      expect(rels).toHaveLength(3);
    });

    it('should filter by type', async () => {
      const consumes = await getOutgoingRelationships(
        storage,
        'ent_func12345678901234567',
        { type: 'consumes' }
      );

      expect(consumes).toHaveLength(1);
      expect(consumes[0].type).toBe('consumes');
    });

    it('should filter by multiple types', async () => {
      const dataFlow = await getOutgoingRelationships(
        storage,
        'ent_func12345678901234567',
        { type: ['consumes', 'produces'] }
      );

      expect(dataFlow).toHaveLength(2);
    });
  });

  describe('getIncomingRelationships', () => {
    beforeEach(async () => {
      await createRelationship(storage, {
        from_id: 'ent_caller1234567890123456',
        to_id: 'ent_target1234567890123456',
        type: 'calls'
      });
      await createRelationship(storage, {
        from_id: 'ent_test12345678901234567',
        to_id: 'ent_target1234567890123456',
        type: 'tested_by'
      });
    });

    it('should get all incoming relationships', async () => {
      const rels = await getIncomingRelationships(
        storage,
        'ent_target1234567890123456'
      );

      expect(rels).toHaveLength(2);
    });

    it('should filter by type', async () => {
      const callers = await getIncomingRelationships(
        storage,
        'ent_target1234567890123456',
        { type: 'calls' }
      );

      expect(callers).toHaveLength(1);
      expect(callers[0].from_id).toBe('ent_caller1234567890123456');
    });
  });

  describe('deleteEntityRelationships', () => {
    it('should delete all relationships for an entity', async () => {
      await createRelationship(storage, {
        from_id: 'ent_entity1234567890123456',
        to_id: 'ent_other12345678901234567',
        type: 'calls'
      });
      await createRelationship(storage, {
        from_id: 'ent_other12345678901234567',
        to_id: 'ent_entity1234567890123456',
        type: 'tested_by'
      });

      const count = await deleteEntityRelationships(
        storage,
        'ent_entity1234567890123456'
      );

      expect(count).toBe(2);

      const outgoing = await getOutgoingRelationships(
        storage,
        'ent_entity1234567890123456'
      );
      const incoming = await getIncomingRelationships(
        storage,
        'ent_entity1234567890123456'
      );

      expect(outgoing).toHaveLength(0);
      expect(incoming).toHaveLength(0);
    });
  });

  describe('helper functions', () => {
    it('getTypeConsumers should find entities consuming a type', async () => {
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_User1234567890123456',
        type: 'consumes'
      });

      const consumers = await getTypeConsumers(storage, 'type_User1234567890123456');
      expect(consumers).toHaveLength(1);
      expect(consumers[0].from_id).toBe('ent_func12345678901234567');
    });

    it('getTypeProducers should find entities producing a type', async () => {
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_User1234567890123456',
        type: 'produces'
      });

      const producers = await getTypeProducers(storage, 'type_User1234567890123456');
      expect(producers).toHaveLength(1);
      expect(producers[0].from_id).toBe('ent_func12345678901234567');
    });

    it('getCallers should find callers of an entity', async () => {
      await createRelationship(storage, {
        from_id: 'ent_caller1234567890123456',
        to_id: 'ent_callee1234567890123456',
        type: 'calls'
      });

      const callers = await getCallers(storage, 'ent_callee1234567890123456');
      expect(callers).toHaveLength(1);
      expect(callers[0].from_id).toBe('ent_caller1234567890123456');
    });
  });

  describe('replaceOutgoingRelationships', () => {
    it('should replace all relationships of a type', async () => {
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_OldA1234567890123456',
        type: 'consumes',
        metadata: { index: 0 }
      });
      await createRelationship(storage, {
        from_id: 'ent_func12345678901234567',
        to_id: 'type_OldB1234567890123456',
        type: 'consumes',
        metadata: { index: 1 }
      });

      const newRels = await replaceOutgoingRelationships(
        storage,
        'ent_func12345678901234567',
        'consumes',
        [
          { to_id: 'type_NewA1234567890123456', metadata: { index: 0 } },
          { to_id: 'type_NewB1234567890123456', metadata: { index: 1 } },
          { to_id: 'type_NewC1234567890123456', metadata: { index: 2 } }
        ]
      );

      expect(newRels).toHaveLength(3);

      const consumes = await getOutgoingRelationships(
        storage,
        'ent_func12345678901234567',
        { type: 'consumes' }
      );

      expect(consumes).toHaveLength(3);
      expect(consumes.map(r => r.to_id).sort()).toEqual([
        'type_NewA1234567890123456',
        'type_NewB1234567890123456',
        'type_NewC1234567890123456'
      ]);
    });
  });
});
