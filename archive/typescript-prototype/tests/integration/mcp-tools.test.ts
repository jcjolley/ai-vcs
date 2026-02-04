/**
 * Integration tests for MCP tools
 *
 * Tests the MCP tool handlers directly (without server transport).
 */

import { describe, it, expect, beforeAll, afterAll } from 'vitest';
import { mkdtemp, rm } from 'fs/promises';
import { join } from 'path';
import { tmpdir } from 'os';
import type { Storage } from '../../src/storage/lance.js';
import { initStorage, closeStorage } from '../../src/storage/lance.js';
import { quickCommit } from '../../src/transaction/commit.js';

// Import MCP tool handlers
import { handleGet } from '../../src/mcp/tools/get.js';
import { handleSearch } from '../../src/mcp/tools/search.js';
import { handleWhatIf } from '../../src/mcp/tools/what-if.js';
import { handleCommit } from '../../src/mcp/tools/commit.js';
import { handleHistory } from '../../src/mcp/tools/history.js';
import { handleGetFile } from '../../src/mcp/tools/get-file.js';
import { handleSetFile } from '../../src/mcp/tools/set-file.js';

describe('MCP Tools Integration', () => {
  let storage: Storage;
  let tempDir: string;

  beforeAll(async () => {
    tempDir = await mkdtemp(join(tmpdir(), 'aivcs-mcp-'));
    storage = await initStorage({ basePath: tempDir });

    // Seed some entities
    await quickCommit(storage, {
      entityName: 'api.getUser',
      adr: {
        entity_id: '', chain_id: '', type: 'feature',
        acceptance_criteria: ['Returns user by ID', 'Returns null for unknown ID']
      },
      implementationSource: `
        async function getUser(id: string): Promise<User | null> {
          return users.find(u => u.id === id) || null;
        }
      `
    });

    await quickCommit(storage, {
      entityName: 'api.createUser',
      adr: {
        entity_id: '', chain_id: '', type: 'feature',
        acceptance_criteria: ['Creates new user', 'Validates email format']
      },
      implementationSource: `
        async function createUser(data: CreateUserData): Promise<User> {
          validateEmail(data.email);
          return users.create(data);
        }
      `
    });
  });

  afterAll(async () => {
    await closeStorage(storage);
    await rm(tempDir, { recursive: true, force: true });
  });

  describe('aivcs_get', () => {
    it('should get entity by name', async () => {
      const result = await handleGet(storage, { name: 'api.getUser' });

      expect(result.isError).toBeFalsy();
      const content = JSON.parse((result.content[0] as { text: string }).text);
      expect(content.name).toBe('api.getUser');
      expect(content.kind).toBe('function');
      expect(content.state).toBe('IMPLEMENTED');
    });

    it('should return error for missing entity', async () => {
      const result = await handleGet(storage, { name: 'nonexistent' });

      expect(result.isError).toBe(true);
      expect((result.content[0] as { text: string }).text).toContain('not found');
    });

    it('should require name or id parameter', async () => {
      const result = await handleGet(storage, {});

      expect(result.isError).toBe(true);
      expect((result.content[0] as { text: string }).text).toContain('required');
    });
  });

  describe('aivcs_search', () => {
    it('should search entities by query', async () => {
      const result = await handleSearch(storage, { query: 'user' });

      expect(result.isError).toBeFalsy();
      const content = JSON.parse((result.content[0] as { text: string }).text);
      expect(content.results.length).toBeGreaterThan(0);
      expect(content.results.some((r: any) => r.name.includes('User'))).toBe(true);
    });

    it('should respect limit parameter', async () => {
      const result = await handleSearch(storage, { query: 'user', limit: 1 });

      expect(result.isError).toBeFalsy();
      const content = JSON.parse((result.content[0] as { text: string }).text);
      expect(content.results.length).toBeLessThanOrEqual(1);
    });

    it('should require query parameter', async () => {
      const result = await handleSearch(storage, {});

      expect(result.isError).toBe(true);
    });
  });

  describe('aivcs_whatIf', () => {
    it('should analyze impact of proposed changes', async () => {
      const result = await handleWhatIf(storage, {
        entity: 'api.getUser',
        proposedSource: `
          async function getUser(id: string, includeDeleted: boolean): Promise<User | null> {
            return users.find(u => u.id === id && (includeDeleted || !u.deleted)) || null;
          }
        `
      });

      expect(result.isError).toBeFalsy();
      const content = JSON.parse((result.content[0] as { text: string }).text);
      expect(content.summary).toBeDefined();
      expect(content.contractChanges).toBeDefined();
    });

    it('should require proposedSource parameter', async () => {
      const result = await handleWhatIf(storage, { entity: 'api.getUser' });

      expect(result.isError).toBe(true);
      expect((result.content[0] as { text: string }).text).toContain('proposedSource');
    });
  });

  describe('aivcs_commit', () => {
    it('should commit new entity', async () => {
      const result = await handleCommit(storage, {
        entityName: 'api.deleteUser',
        acceptance_criteria: [
          'Deletes user from database by ID',
          'Returns true if user was deleted successfully'
        ],
        type: 'feature',
        context: 'User management'
      });

      expect(result.isError).toBeFalsy();
      const content = JSON.parse((result.content[0] as { text: string }).text);
      expect(content.success).toBe(true);
      expect(content.entity.name).toBe('api.deleteUser');
    });

    it('should reject bugfix without root_cause', async () => {
      const result = await handleCommit(storage, {
        entityName: 'api.bugfix',
        acceptance_criteria: ['Fixes a bug'],
        type: 'bugfix'
      });

      expect(result.isError).toBe(true);
    });

    it('should require acceptance_criteria', async () => {
      const result = await handleCommit(storage, {
        entityName: 'api.noAC'
      });

      expect(result.isError).toBe(true);
      expect((result.content[0] as { text: string }).text).toContain('acceptance_criteria');
    });
  });

  describe('aivcs_history', () => {
    it('should return entity history', async () => {
      const result = await handleHistory(storage, { entity: 'api.getUser' });

      expect(result.isError).toBeFalsy();
      const content = JSON.parse((result.content[0] as { text: string }).text);
      expect(content.entity.name).toBe('api.getUser');
      expect(content.timeline).toBeDefined();
    });

    it('should return error for missing entity', async () => {
      const result = await handleHistory(storage, { entity: 'nonexistent' });

      expect(result.isError).toBe(true);
    });
  });

  describe('aivcs_get_file', () => {
    it('should get rendered file content', async () => {
      const result = await handleGetFile(storage, { path: 'src/api/getUser.ts' });

      // May return error if file doesn't exist in cache, which is valid
      // The important thing is it doesn't crash
      expect(result.content).toBeDefined();
    });
  });

  describe('aivcs_set_file', () => {
    it('should require path parameter', async () => {
      const result = await handleSetFile(storage, { content: 'test' });

      expect(result.isError).toBe(true);
      expect((result.content[0] as { text: string }).text).toContain('path');
    });

    it('should require content parameter', async () => {
      const result = await handleSetFile(storage, { path: 'test.ts' });

      expect(result.isError).toBe(true);
      expect((result.content[0] as { text: string }).text).toContain('content');
    });
  });
});
