/**
 * ADR - Architecture Decision Record
 *
 * ADRs are mandatory for every change. Acceptance Criteria (AC) is the
 * primary specification - tests prove AC, implementation achieves AC.
 */

export type ADRType =
  | 'feature'   // New functionality
  | 'bugfix'    // Fix for existing functionality
  | 'refactor'  // Code improvement without behavior change
  | 'typo'      // Minor text/naming fix
  | 'test'      // Test-only change
  | 'docs';     // Documentation change

export interface Alternative {
  /** The alternative approach considered */
  option: string;

  /** Why it was rejected */
  rejected: string;
}

export interface ADR {
  /** ULID with prefix: "adr_01HXK5N2P3..." */
  id: string;

  /** Entity this ADR belongs to */
  entity_id: string;

  /** Transaction/Chain this belongs to */
  chain_id: string;

  /** PRIMARY - the specification. Must be non-empty. */
  acceptance_criteria: string[];

  /** Classification of the change */
  type: ADRType;

  /** Why this change is being made */
  context: string | null;

  /** Other approaches considered */
  alternatives: Alternative[] | null;

  /** Known impacts of this change */
  consequences: string[] | null;

  /** For bugfix type: what caused the bug */
  root_cause: string | null;

  /** Creation timestamp */
  created_at: number;
}

/**
 * Input for creating a new ADR
 */
export interface ADRInput {
  entity_id: string;
  chain_id: string;
  acceptance_criteria: string[];
  type: ADRType;
  context?: string | null;
  alternatives?: Alternative[] | null;
  consequences?: string[] | null;
  root_cause?: string | null;
}

/**
 * Validate ADR input
 */
export function validateADRInput(input: ADRInput): { valid: boolean; errors: string[] } {
  const errors: string[] = [];

  if (!input.acceptance_criteria || input.acceptance_criteria.length === 0) {
    errors.push('acceptance_criteria must be non-empty');
  }

  for (const ac of input.acceptance_criteria ?? []) {
    if (typeof ac !== 'string' || ac.trim().length === 0) {
      errors.push('Each acceptance criterion must be a non-empty string');
    }
  }

  const validTypes: ADRType[] = ['feature', 'bugfix', 'refactor', 'typo', 'test', 'docs'];
  if (!validTypes.includes(input.type)) {
    errors.push(`type must be one of: ${validTypes.join(', ')}`);
  }

  if (input.type === 'bugfix' && !input.root_cause) {
    errors.push('root_cause is required for bugfix type');
  }

  return { valid: errors.length === 0, errors };
}
