/**
 * Relationship - Graph edges between entities and types
 *
 * Relationships model:
 * - Entity → Entity: calls, implements, tested_by, contains, imports, documents
 * - Entity → Type: consumes, produces, throws, defines
 * - Type → Type: generic_of, type_param, union_of, intersection_of, field_of
 */

export type RelationshipType =
  // Entity → Entity
  | 'calls'        // Function calls another function
  | 'implements'   // Class implements interface
  | 'tested_by'    // Entity is tested by test entity
  | 'contains'     // Module contains entity (parent-child)
  | 'imports'      // Entity imports another entity
  | 'documents'    // Documentation entity documents another

  // Entity → Type
  | 'consumes'     // Function parameter type
  | 'produces'     // Function return type
  | 'throws'       // Function throws this error type
  | 'defines'      // Entity defines this type

  // Type → Type
  | 'generic_of'   // Promise<T> --generic_of--> Promise
  | 'type_param'   // Promise<JwtToken> --type_param[0]--> JwtToken
  | 'union_of'     // A | B --union_of--> A, --union_of--> B
  | 'intersection_of'  // A & B --intersection_of--> A
  | 'field_of';    // { foo: string } --field_of[foo]--> string

export type Certainty =
  | 'static'    // Determined from static analysis
  | 'config'    // From configuration
  | 'observed'  // From runtime observation
  | 'unknown';  // Uncertain

export interface RelationshipMetadata {
  /** Parameter label for consumes edges */
  label?: string;

  /** Parameter index for ordered relationships */
  index?: number;

  /** Whether the parameter is optional */
  optional?: boolean;

  /** Certainty level of the relationship */
  certainty?: Certainty;

  /** Source of the relationship (file, line, etc.) */
  source?: string;

  /** Additional context */
  [key: string]: unknown;
}

export interface Relationship {
  /** Entity or Type ID */
  from_id: string;

  /** Entity or Type ID */
  to_id: string;

  /** Relationship classification */
  type: RelationshipType;

  /** Additional metadata */
  metadata: RelationshipMetadata;
}

/**
 * Input for creating a new relationship
 */
export interface RelationshipInput {
  from_id: string;
  to_id: string;
  type: RelationshipType;
  metadata?: RelationshipMetadata;
}

/**
 * Check if relationship type connects entities
 */
export function isEntityToEntity(type: RelationshipType): boolean {
  return ['calls', 'implements', 'tested_by', 'contains', 'imports', 'documents'].includes(type);
}

/**
 * Check if relationship type connects entity to type
 */
export function isEntityToType(type: RelationshipType): boolean {
  return ['consumes', 'produces', 'throws', 'defines'].includes(type);
}

/**
 * Check if relationship type connects types
 */
export function isTypeToType(type: RelationshipType): boolean {
  return ['generic_of', 'type_param', 'union_of', 'intersection_of', 'field_of'].includes(type);
}
