import { describe, it, expect } from 'vitest';
import {
  generateId,
  getIdType,
  validateIdType,
  extractUlid,
  isValidIdFormat,
  compareIds,
  ID_PREFIXES
} from '../../../src/utils/id.js';

describe('ID Generation', () => {
  describe('generateId', () => {
    it('should generate entity IDs with ent_ prefix', () => {
      const id = generateId('entity');
      expect(id).toMatch(/^ent_[0-9A-Z]{26}$/);
    });

    it('should generate transaction IDs with tx_ prefix', () => {
      const id = generateId('transaction');
      expect(id).toMatch(/^tx_[0-9A-Z]{26}$/);
    });

    it('should generate ADR IDs with adr_ prefix', () => {
      const id = generateId('adr');
      expect(id).toMatch(/^adr_[0-9A-Z]{26}$/);
    });

    it('should generate unique IDs', () => {
      const ids = new Set<string>();
      for (let i = 0; i < 100; i++) {
        ids.add(generateId('entity'));
      }
      expect(ids.size).toBe(100);
    });

    it('should generate IDs with timestamp component', () => {
      const id1 = generateId('entity');
      const id2 = generateId('entity');

      // Both IDs should have the same prefix
      expect(id1.slice(0, 4)).toBe('ent_');
      expect(id2.slice(0, 4)).toBe('ent_');

      // The ULID portions should be 26 characters
      expect(id1.slice(4).length).toBe(26);
      expect(id2.slice(4).length).toBe(26);

      // Note: IDs generated in same millisecond may not be strictly ordered
      // due to random component, but they will be approximately time-ordered
    });
  });

  describe('getIdType', () => {
    it('should extract entity type', () => {
      expect(getIdType('ent_01HXK5N2P3Q4R5S6T7V8W9X0Y1')).toBe('entity');
    });

    it('should extract transaction type', () => {
      expect(getIdType('tx_01HXK5N2P3Q4R5S6T7V8W9X0Y2')).toBe('transaction');
    });

    it('should return null for unknown prefixes', () => {
      expect(getIdType('unknown_01HXK5N2P3Q4R5S6T7V8W9X0Y1')).toBeNull();
    });

    it('should return null for invalid format', () => {
      expect(getIdType('invalid')).toBeNull();
    });
  });

  describe('validateIdType', () => {
    it('should validate correct type', () => {
      const id = generateId('entity');
      expect(validateIdType(id, 'entity')).toBe(true);
    });

    it('should reject incorrect type', () => {
      const id = generateId('entity');
      expect(validateIdType(id, 'transaction')).toBe(false);
    });
  });

  describe('extractUlid', () => {
    it('should extract ULID from prefixed ID', () => {
      const ulid = extractUlid('ent_01HXK5N2P3Q4R5S6T7V8W9X0Y1');
      expect(ulid).toBe('01HXK5N2P3Q4R5S6T7V8W9X0Y1');
    });
  });

  describe('isValidIdFormat', () => {
    it('should accept valid entity ID', () => {
      const id = generateId('entity');
      expect(isValidIdFormat(id)).toBe(true);
    });

    it('should accept valid transaction ID', () => {
      const id = generateId('transaction');
      expect(isValidIdFormat(id)).toBe(true);
    });

    it('should reject ID without prefix', () => {
      expect(isValidIdFormat('01HXK5N2P3Q4R5S6T7V8W9X0Y1')).toBe(false);
    });

    it('should reject ID with unknown prefix', () => {
      expect(isValidIdFormat('xyz_01HXK5N2P3Q4R5S6T7V8W9X0Y1')).toBe(false);
    });

    it('should reject ID with wrong length', () => {
      expect(isValidIdFormat('ent_123')).toBe(false);
    });

    it('should reject ID with invalid characters', () => {
      expect(isValidIdFormat('ent_01HXK5N2P3Q4R5S6T7V8W9X0!!')).toBe(false);
    });
  });

  describe('compareIds', () => {
    it('should compare IDs chronologically', async () => {
      const id1 = generateId('entity');
      // Wait 2ms to ensure different timestamp
      await new Promise(resolve => setTimeout(resolve, 2));
      const id2 = generateId('entity');

      // id2 was created after id1, so id1 < id2
      expect(compareIds(id1, id2)).toBeLessThan(0);
      expect(compareIds(id2, id1)).toBeGreaterThan(0);
      expect(compareIds(id1, id1)).toBe(0);
    });
  });

  describe('ID_PREFIXES', () => {
    it('should have all expected prefixes', () => {
      expect(ID_PREFIXES.entity).toBe('ent');
      expect(ID_PREFIXES.transaction).toBe('tx');
      expect(ID_PREFIXES.adr).toBe('adr');
      expect(ID_PREFIXES.commit).toBe('commit');
      expect(ID_PREFIXES.type).toBe('type');
    });
  });
});
