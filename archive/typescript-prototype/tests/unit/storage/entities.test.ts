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
  createEntity,
  getEntityById,
  getEntityByName,
  updateEntity,
  deleteEntity,
  listEntities,
  transitionEntityState,
  entityNameExists
} from '../../../src/storage/entities.js';

describe('Entity Storage', () => {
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

  describe('createEntity', () => {
    it('should create an entity with default values', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      expect(entity.id).toMatch(/^ent_/);
      expect(entity.name).toBe('auth.login');
      expect(entity.kind).toBe('function');
      expect(entity.state).toBe('DEFINED');
      expect(entity.source).toBeNull();
      expect(entity.parent_id).toBeNull();
      expect(entity.embedding).toHaveLength(384);
      expect(entity.previous_names).toEqual([]);
      expect(entity.created_at).toBeGreaterThan(0);
      expect(entity.modified_at).toBe(entity.created_at);
    });

    it('should create entity with all fields', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function',
        parent_id: 'ent_parent123456789012345678',
        source: 'function login() {}',
        file_path: 'src/auth/login.ts',
        version_ns: 'v1'
      });

      expect(entity.parent_id).toBe('ent_parent123456789012345678');
      expect(entity.source).toBe('function login() {}');
      expect(entity.file_path).toBe('src/auth/login.ts');
      expect(entity.version_ns).toBe('v1');
    });
  });

  describe('getEntityById', () => {
    it('should retrieve an entity by ID', async () => {
      const created = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const retrieved = await getEntityById(storage, created.id);

      expect(retrieved).not.toBeNull();
      expect(retrieved!.id).toBe(created.id);
      expect(retrieved!.name).toBe('auth.login');
    });

    it('should return null for non-existent ID', async () => {
      const result = await getEntityById(storage, 'ent_nonexistent12345678901');
      expect(result).toBeNull();
    });
  });

  describe('getEntityByName', () => {
    it('should retrieve an entity by name', async () => {
      await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const retrieved = await getEntityByName(storage, 'auth.login');

      expect(retrieved).not.toBeNull();
      expect(retrieved!.name).toBe('auth.login');
    });

    it('should return null for non-existent name', async () => {
      const result = await getEntityByName(storage, 'nonexistent');
      expect(result).toBeNull();
    });
  });

  describe('updateEntity', () => {
    it('should update entity fields', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const updated = await updateEntity(storage, entity.id, {
        source: 'function login() { return true; }'
      });

      expect(updated.source).toBe('function login() { return true; }');
      expect(updated.modified_at).toBeGreaterThan(entity.modified_at);
    });

    it('should track name changes in previous_names', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const updated = await updateEntity(storage, entity.id, {
        name: 'auth.authenticate'
      });

      expect(updated.name).toBe('auth.authenticate');
      expect(updated.previous_names).toContain('auth.login');
    });

    it('should throw for non-existent entity', async () => {
      await expect(
        updateEntity(storage, 'ent_nonexistent12345678901', { source: 'test' })
      ).rejects.toMatchObject({
        code: 'ENTITY_NOT_FOUND'
      });
    });
  });

  describe('deleteEntity', () => {
    it('should delete an entity', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const deleted = await deleteEntity(storage, entity.id);
      expect(deleted).toBe(true);

      const retrieved = await getEntityById(storage, entity.id);
      expect(retrieved).toBeNull();
    });

    it('should return false for non-existent entity', async () => {
      const deleted = await deleteEntity(storage, 'ent_nonexistent12345678901');
      expect(deleted).toBe(false);
    });
  });

  describe('listEntities', () => {
    beforeEach(async () => {
      await createEntity(storage, { name: 'auth.login', kind: 'function' });
      await createEntity(storage, { name: 'auth.logout', kind: 'function' });
      await createEntity(storage, { name: 'User', kind: 'type' });
    });

    it('should list all entities', async () => {
      const entities = await listEntities(storage);
      expect(entities).toHaveLength(3);
    });

    it('should filter by kind', async () => {
      const functions = await listEntities(storage, { kind: 'function' });
      expect(functions).toHaveLength(2);

      const types = await listEntities(storage, { kind: 'type' });
      expect(types).toHaveLength(1);
    });

    it('should filter by state', async () => {
      const defined = await listEntities(storage, { state: 'DEFINED' });
      expect(defined).toHaveLength(3);

      const implemented = await listEntities(storage, { state: 'IMPLEMENTED' });
      expect(implemented).toHaveLength(0);
    });

    it('should respect limit', async () => {
      const limited = await listEntities(storage, { limit: 2 });
      expect(limited).toHaveLength(2);
    });
  });

  describe('transitionEntityState', () => {
    it('should transition from DEFINED to SPECIFIED', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const updated = await transitionEntityState(storage, entity.id, 'SPECIFIED');
      expect(updated.state).toBe('SPECIFIED');
    });

    it('should transition from SPECIFIED to IMPLEMENTED', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      await transitionEntityState(storage, entity.id, 'SPECIFIED');
      const updated = await transitionEntityState(storage, entity.id, 'IMPLEMENTED');

      expect(updated.state).toBe('IMPLEMENTED');
    });

    it('should reject invalid transitions', async () => {
      const entity = await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      // Cannot go directly from DEFINED to IMPLEMENTED
      await expect(
        transitionEntityState(storage, entity.id, 'IMPLEMENTED')
      ).rejects.toMatchObject({
        code: 'INVALID_STATE_TRANSITION'
      });
    });
  });

  describe('entityNameExists', () => {
    it('should return true for existing name', async () => {
      await createEntity(storage, {
        name: 'auth.login',
        kind: 'function'
      });

      const exists = await entityNameExists(storage, 'auth.login');
      expect(exists).toBe(true);
    });

    it('should return false for non-existent name', async () => {
      const exists = await entityNameExists(storage, 'nonexistent');
      expect(exists).toBe(false);
    });
  });
});
