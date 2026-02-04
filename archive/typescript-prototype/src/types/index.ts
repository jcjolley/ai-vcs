/**
 * Type exports for AI-VCS
 */

// Entity types
export type {
  EntityKind,
  EntityState,
  Entity,
  EntityInput,
  EntityWithContext,
  TypeReference,
  EntityReference,
  ADRReference
} from './entity.js';

// Type node types
export type {
  TypeKind,
  TypeNode,
  TypeNodeInput,
  PrimitiveType
} from './type-node.js';

export {
  PRIMITIVE_TYPES,
  isPrimitiveType,
  makeParameterizedTypeId,
  parseParameterizedTypeId
} from './type-node.js';

// Relationship types
export type {
  RelationshipType,
  Certainty,
  RelationshipMetadata,
  Relationship,
  RelationshipInput
} from './relationship.js';

export {
  isEntityToEntity,
  isEntityToType,
  isTypeToType
} from './relationship.js';

// ADR types
export type {
  ADRType,
  Alternative,
  ADR,
  ADRInput
} from './adr.js';

export { validateADRInput } from './adr.js';

// Chain types
export type {
  ChainType,
  ChainPhase,
  Chain,
  ChainInput
} from './chain.js';

export {
  canTransitionPhase,
  isTerminalPhase,
  getPhaseRequirements
} from './chain.js';

// Import ChainPhase as value for use in ErrorDetails
import type { ChainPhase as ChainPhaseType } from './chain.js';

// Error types
export interface AIVCSError {
  code: string;
  message: string;
  details?: ErrorDetails;
}

export interface ErrorDetails {
  phase_required?: ChainPhaseType;
  uncovered_ac?: string[];
  parse_errors?: ParseError[];
  test_failures?: TestFailure[];
  suggestions?: string[];
}

export interface ParseError {
  line: number;
  column: number;
  message: string;
}

export interface TestFailure {
  test_name: string;
  error: string;
}

// Error codes
export const ErrorCodes = {
  ENTITY_NOT_FOUND: 'ENTITY_NOT_FOUND',
  ENTITY_EXISTS: 'ENTITY_EXISTS',
  VALIDATION_FAILED: 'VALIDATION_FAILED',
  PARSE_ERROR: 'PARSE_ERROR',
  TESTS_FAILED: 'TESTS_FAILED',
  PHASE_VIOLATION: 'PHASE_VIOLATION',
  TRANSACTION_CONFLICT: 'TRANSACTION_CONFLICT',
  COHERENCE_VIOLATION: 'COHERENCE_VIOLATION',
  AC_NOT_COVERED: 'AC_NOT_COVERED',
  TYPE_NOT_FOUND: 'TYPE_NOT_FOUND',
  CHAIN_NOT_FOUND: 'CHAIN_NOT_FOUND',
  ADR_NOT_FOUND: 'ADR_NOT_FOUND',
  INVALID_STATE_TRANSITION: 'INVALID_STATE_TRANSITION'
} as const;

export type ErrorCode = typeof ErrorCodes[keyof typeof ErrorCodes];
