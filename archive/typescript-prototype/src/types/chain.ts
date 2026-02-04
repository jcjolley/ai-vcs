/**
 * Chain - Transaction and operation tracking
 *
 * Chains track:
 * - Transactions: AC→Tests→Implementation pipeline
 * - Propagations: Cascading changes from modifications
 * - Explorations: Discovery sessions (deferred for MVP)
 */

export type ChainType =
  | 'transaction'   // Standard commit pipeline
  | 'propagation'   // Cascading change from another entity
  | 'exploration';  // Discovery mode (deferred)

export type ChainPhase =
  | 'DEFINE'      // ADR with AC provided
  | 'SPECIFY'     // Tests covering AC provided
  | 'IMPLEMENT'   // Implementation provided
  | 'COMMITTED'   // Successfully committed
  | 'ABANDONED'   // Rolled back or cancelled
  | 'BLOCKED';    // Waiting on conflict resolution

export interface Chain {
  /** ULID with prefix: "tx_01HXK5N2P3..." */
  id: string;

  /** Chain classification */
  type: ChainType;

  /** Human-readable name */
  name: string;

  /** Current phase in pipeline */
  phase: ChainPhase;

  /** Entity IDs modified in this chain */
  entities_touched: string[];

  /** Type IDs modified in this chain */
  types_touched: string[];

  /** Associated ADR ID */
  adr_id: string | null;

  /** When chain started */
  started_at: number;

  /** When chain committed (null if not committed) */
  committed_at: number | null;

  /** LanceDB version when chain started (for conflict detection) */
  base_version: number;
}

/**
 * Input for creating a new chain
 */
export interface ChainInput {
  type: ChainType;
  name: string;
  base_version?: number;
}

/**
 * Check if chain can transition to new phase
 */
export function canTransitionPhase(current: ChainPhase, target: ChainPhase): boolean {
  const validTransitions: Record<ChainPhase, ChainPhase[]> = {
    'DEFINE': ['SPECIFY', 'ABANDONED'],
    'SPECIFY': ['IMPLEMENT', 'DEFINE', 'ABANDONED'],
    'IMPLEMENT': ['COMMITTED', 'SPECIFY', 'ABANDONED', 'BLOCKED'],
    'COMMITTED': [],  // Terminal state
    'ABANDONED': [],  // Terminal state
    'BLOCKED': ['IMPLEMENT', 'ABANDONED']
  };

  return validTransitions[current]?.includes(target) ?? false;
}

/**
 * Check if chain is in a terminal state
 */
export function isTerminalPhase(phase: ChainPhase): boolean {
  return phase === 'COMMITTED' || phase === 'ABANDONED';
}

/**
 * Get required data for each phase
 */
export function getPhaseRequirements(phase: ChainPhase): string[] {
  switch (phase) {
    case 'DEFINE':
      return ['ADR with acceptance_criteria'];
    case 'SPECIFY':
      return ['Tests covering all acceptance_criteria'];
    case 'IMPLEMENT':
      return ['Implementation that passes all tests'];
    case 'COMMITTED':
      return [];
    case 'ABANDONED':
      return [];
    case 'BLOCKED':
      return ['Conflict resolution'];
  }
}
