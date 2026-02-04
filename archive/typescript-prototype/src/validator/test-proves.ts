/**
 * test_proves validation
 *
 * Maps tests to acceptance criteria via prefix matching.
 * From design doc §5.3.1
 */

export interface TestProvesResult {
  valid: boolean;
  errors: string[];
  coverage: Map<number, string[]>;  // AC index → prove strings that cover it
}

/**
 * Minimum length for a test_proves entry
 * Short strings don't provide meaningful matching
 */
const MIN_PROVE_LENGTH = 20;

/**
 * Validate test_proves mapping against acceptance criteria
 *
 * Each entry in test_proves must:
 * 1. Be at least MIN_PROVE_LENGTH characters
 * 2. Be a unique prefix of exactly one AC item
 * 3. All AC items must be covered
 *
 * @example
 * acceptance_criteria: [
 *   "Returns session token for valid credentials",
 *   "Throws InvalidCredentials for bad password",
 *   "Throws RateLimited after 5 failures"
 * ]
 *
 * test_proves: [
 *   "Returns session token for",     // ✓ matches AC[0]
 *   "Throws InvalidCredentials",     // ✓ matches AC[1]
 *   "Throws RateLimited after"       // ✓ matches AC[2]
 * ]
 */
export function validateTestProves(
  acceptanceCriteria: string[],
  testProves: string[]
): TestProvesResult {
  const errors: string[] = [];
  const coverage = new Map<number, string[]>();

  // Initialize coverage map
  for (let i = 0; i < acceptanceCriteria.length; i++) {
    coverage.set(i, []);
  }

  // Validate each test_proves entry
  for (const prove of testProves) {
    // Check minimum length
    if (prove.length < MIN_PROVE_LENGTH) {
      errors.push(
        `test_proves entry too short (min ${MIN_PROVE_LENGTH} chars): "${prove}"`
      );
      continue;
    }

    // Find matching AC items (must be unique prefix)
    const matches = acceptanceCriteria
      .map((ac, idx) => ({ ac, idx }))
      .filter(({ ac }) => ac.startsWith(prove));

    if (matches.length === 0) {
      errors.push(`No AC matches: "${prove}"`);
    } else if (matches.length > 1) {
      errors.push(
        `Ambiguous match: "${prove}" matches ${matches.length} AC items`
      );
    } else {
      const idx = matches[0].idx;
      coverage.get(idx)!.push(prove);
    }
  }

  // Check all AC items are covered
  acceptanceCriteria.forEach((ac, idx) => {
    if (coverage.get(idx)!.length === 0) {
      errors.push(`Uncovered AC[${idx}]: "${ac}"`);
    }
  });

  return {
    valid: errors.length === 0,
    errors,
    coverage
  };
}

/**
 * Generate suggested test_proves entries for given AC
 *
 * Useful for helping users understand the required format
 */
export function suggestTestProves(acceptanceCriteria: string[]): string[] {
  return acceptanceCriteria.map(ac => {
    // Take a prefix that's at least MIN_PROVE_LENGTH chars
    // Try to break at word boundary
    if (ac.length <= MIN_PROVE_LENGTH) {
      return ac;
    }

    let endIdx = MIN_PROVE_LENGTH;
    // Extend to word boundary if needed
    while (endIdx < ac.length && ac[endIdx] !== ' ') {
      endIdx++;
    }

    return ac.slice(0, endIdx);
  });
}

/**
 * Check if a single test_proves entry matches an AC
 */
export function matchesAC(prove: string, ac: string): boolean {
  return ac.startsWith(prove);
}

/**
 * Find which AC index a prove string matches
 * Returns -1 if no match or ambiguous
 */
export function findACMatch(
  prove: string,
  acceptanceCriteria: string[]
): number {
  const matches = acceptanceCriteria
    .map((ac, idx) => ({ ac, idx }))
    .filter(({ ac }) => ac.startsWith(prove));

  if (matches.length === 1) {
    return matches[0].idx;
  }

  return -1;
}

/**
 * Summarize coverage status
 */
export function summarizeCoverage(
  acceptanceCriteria: string[],
  coverage: Map<number, string[]>
): {
  covered: number;
  total: number;
  uncoveredIndices: number[];
  overCoveredIndices: number[];
} {
  let covered = 0;
  const uncoveredIndices: number[] = [];
  const overCoveredIndices: number[] = [];

  for (let i = 0; i < acceptanceCriteria.length; i++) {
    const proves = coverage.get(i) ?? [];
    if (proves.length === 0) {
      uncoveredIndices.push(i);
    } else {
      covered++;
      if (proves.length > 1) {
        overCoveredIndices.push(i);
      }
    }
  }

  return {
    covered,
    total: acceptanceCriteria.length,
    uncoveredIndices,
    overCoveredIndices
  };
}
