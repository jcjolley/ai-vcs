/**
 * ID Generation utilities
 *
 * All IDs use ULID (Universally Unique Lexicographically Sortable Identifier)
 * with a type prefix for clarity and debugging.
 */

import { ulid } from 'ulid';

/**
 * ID prefixes by type
 */
export const ID_PREFIXES = {
  entity: 'ent',
  transaction: 'tx',
  adr: 'adr',
  commit: 'commit',
  type: 'type',
  chain: 'chain',
  relationship: 'rel'
} as const;

export type IdType = keyof typeof ID_PREFIXES;

/**
 * Generate a prefixed ULID
 *
 * @example
 * generateId('entity')  // => "ent_01HXK5N2P3Q4R5S6T7V8W9X0Y1"
 * generateId('transaction')  // => "tx_01HXK5N2P3Q4R5S6T7V8W9X0Y2"
 */
export function generateId(type: IdType): string {
  return `${ID_PREFIXES[type]}_${ulid()}`;
}

/**
 * Extract the type from a prefixed ID
 *
 * @example
 * getIdType("ent_01HXK5N2P3Q4R5S6T7V8W9X0Y1")  // => "entity"
 * getIdType("tx_01HXK5N2P3Q4R5S6T7V8W9X0Y2")   // => "transaction"
 */
export function getIdType(id: string): IdType | null {
  const prefix = id.split('_')[0];
  for (const [type, p] of Object.entries(ID_PREFIXES)) {
    if (p === prefix) {
      return type as IdType;
    }
  }
  return null;
}

/**
 * Validate that an ID has the expected prefix
 *
 * @example
 * validateIdType("ent_01HXK5N2P3...", "entity")  // => true
 * validateIdType("tx_01HXK5N2P3...", "entity")   // => false
 */
export function validateIdType(id: string, expectedType: IdType): boolean {
  return getIdType(id) === expectedType;
}

/**
 * Extract the ULID portion from a prefixed ID
 *
 * @example
 * extractUlid("ent_01HXK5N2P3Q4R5S6T7V8W9X0Y1")  // => "01HXK5N2P3Q4R5S6T7V8W9X0Y1"
 */
export function extractUlid(id: string): string {
  const parts = id.split('_');
  return parts.slice(1).join('_');
}

/**
 * Get timestamp from a ULID-based ID
 * ULIDs encode creation time in the first 10 characters
 *
 * @example
 * getIdTimestamp("ent_01HXK5N2P3Q4R5S6T7V8W9X0Y1")  // => Date object
 */
export function getIdTimestamp(id: string): Date {
  const ulidPart = extractUlid(id);
  // ULID timestamp is encoded in first 10 characters (48-bit ms timestamp)
  // This is a simplified extraction - for full precision use a ULID library
  const timestamp = parseInt(ulidPart.slice(0, 10), 32);
  return new Date(timestamp);
}

/**
 * Compare two IDs chronologically
 * ULIDs are lexicographically sortable by time
 */
export function compareIds(a: string, b: string): number {
  const ulidA = extractUlid(a);
  const ulidB = extractUlid(b);
  return ulidA.localeCompare(ulidB);
}

/**
 * Check if an ID appears to be valid format
 * Does not check if the ID exists in storage
 */
export function isValidIdFormat(id: string): boolean {
  const parts = id.split('_');
  if (parts.length < 2) return false;

  const prefix = parts[0];
  const ulidPart = parts.slice(1).join('_');

  // Check prefix is known
  const validPrefixes = Object.values(ID_PREFIXES);
  if (!validPrefixes.includes(prefix as typeof validPrefixes[number])) {
    return false;
  }

  // Check ULID part is 26 characters (standard ULID length)
  if (ulidPart.length !== 26) return false;

  // Check ULID uses valid Crockford Base32 characters
  const validChars = /^[0-9A-HJKMNP-TV-Z]+$/i;
  return validChars.test(ulidPart);
}
