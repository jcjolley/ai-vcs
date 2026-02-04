/**
 * Entity - Core semantic unit in AI-VCS
 *
 * Entities represent functions, classes, modules, methods, types, and tests.
 * They are the source of truth; files are rendered from entities.
 */

export type EntityKind =
  | 'function'
  | 'class'
  | 'module'
  | 'method'
  | 'type'
  | 'test';

export type EntityState =
  | 'DEFINED'      // Has AC, no tests, no implementation
  | 'SPECIFIED'    // Has AC, has tests covering AC, no implementation
  | 'IMPLEMENTED'  // Has AC, has tests, has implementation that passes tests
  | 'FAILING'      // Implementation exists but tests fail
  | 'DEPRECATED';  // Marked for removal

export interface Entity {
  /** ULID with prefix: "ent_01HXK5N2P3..." */
  id: string;

  /** Mutable path: "auth.login" */
  name: string;

  /** Entity type */
  kind: EntityKind;

  /** Containing entity ID (for hierarchy) */
  parent_id: string | null;

  /** Implementation code (null if only DEFINED) */
  source: string | null;

  /** Current lifecycle state */
  state: EntityState;

  /** 384-dim vector for semantic search (MiniLM) */
  embedding: number[];

  /** Version namespace: "v1", "v2" for versioned entities */
  version_ns: string | null;

  /** Rename history */
  previous_names: string[];

  /** Explicit file mapping (null = infer from name) */
  file_path: string | null;

  /** Creation timestamp (ms since epoch) */
  created_at: number;

  /** Last modification timestamp (ms since epoch) */
  modified_at: number;
}

/**
 * Input for creating a new entity
 */
export interface EntityInput {
  name: string;
  kind: EntityKind;
  parent_id?: string | null;
  source?: string | null;
  file_path?: string | null;
  version_ns?: string | null;
}

/**
 * Entity with related context for API responses
 */
export interface EntityWithContext extends Entity {
  acceptance_criteria?: string[];
  consumes?: TypeReference[];
  produces?: TypeReference | null;
  throws?: TypeReference[];
  callers?: EntityReference[];
  tests?: EntityReference[];
  adr_chain?: ADRReference[];
}

export interface TypeReference {
  id: string;
  kind: string;
  label?: string;
  index?: number;
  optional?: boolean;
}

export interface EntityReference {
  id: string;
  name: string;
  kind: EntityKind;
}

export interface ADRReference {
  id: string;
  type: string;
  created_at: number;
}
