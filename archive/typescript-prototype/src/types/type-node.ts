/**
 * TypeNode - Type system nodes in the graph
 *
 * Types are first-class citizens. Function signatures are graph edges,
 * not strings. This enables queryable, language-agnostic type relationships.
 */

export type TypeKind =
  | 'primitive'      // String, Number, Boolean, etc.
  | 'defined'        // User-defined types (interfaces, classes, type aliases)
  | 'parameterized'  // Generic types: Promise<T>, Array<T>
  | 'structural'     // Anonymous types: { foo: string }
  | 'external'       // Types from external packages
  | 'union'          // A | B
  | 'intersection';  // A & B

export interface TypeNode {
  /** Type identifier: "String", "Promise<JwtToken>", "ts:Credentials" */
  id: string;

  /** Type classification */
  kind: TypeKind;

  /** Language: "typescript", "go", null for primitives */
  language: string | null;

  /** Entity ID that defines this type (for defined types) */
  defined_by: string | null;

  /** Package name for external types */
  package: string | null;

  /** Version for external types */
  version: string | null;

  /** Creation timestamp */
  created_at: number;
}

/**
 * Input for creating a new type node
 */
export interface TypeNodeInput {
  id: string;
  kind: TypeKind;
  language?: string | null;
  defined_by?: string | null;
  package?: string | null;
  version?: string | null;
}

/**
 * Built-in primitive types
 */
export const PRIMITIVE_TYPES = [
  'String',
  'Number',
  'Boolean',
  'Null',
  'Undefined',
  'Void',
  'Never',
  'Any',
  'Unknown',
  'Symbol',
  'BigInt'
] as const;

export type PrimitiveType = typeof PRIMITIVE_TYPES[number];

/**
 * Check if a type ID represents a primitive
 */
export function isPrimitiveType(typeId: string): boolean {
  return PRIMITIVE_TYPES.includes(typeId as PrimitiveType);
}

/**
 * Generate a type ID for a parameterized type
 * Example: makeParameterizedTypeId('Promise', ['JwtToken']) => 'Promise<JwtToken>'
 */
export function makeParameterizedTypeId(base: string, params: string[]): string {
  if (params.length === 0) return base;
  return `${base}<${params.join(', ')}>`;
}

/**
 * Parse a parameterized type ID
 * Example: parseParameterizedTypeId('Promise<JwtToken>') => { base: 'Promise', params: ['JwtToken'] }
 */
export function parseParameterizedTypeId(typeId: string): { base: string; params: string[] } {
  const match = typeId.match(/^([^<]+)(?:<(.+)>)?$/);
  if (!match) return { base: typeId, params: [] };

  const base = match[1];
  if (!match[2]) return { base, params: [] };

  // Simple parsing - doesn't handle nested generics perfectly
  // For MVP, this is sufficient
  const params = match[2].split(',').map(p => p.trim());
  return { base, params };
}
