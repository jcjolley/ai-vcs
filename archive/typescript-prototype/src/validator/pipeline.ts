/**
 * Validation pipeline
 *
 * Multi-stage validation for commits:
 * 1. Syntax validation
 * 2. AC validation
 * 3. Coverage validation (test_proves)
 * 4. Type validation
 * 5. Test execution
 * 6. Coherence check
 */

import type { Storage } from '../storage/lance.js';
import type { ADRInput, AIVCSError, ErrorDetails } from '../types/index.js';
import { ErrorCodes } from '../types/index.js';
import { parseTypeScript, extractDataFlow } from '../parser/index.js';
import { validateTestProves } from './test-proves.js';
import { runTests, type TestResult } from './test-runner.js';
import { validateADRInput } from '../types/adr.js';

export interface ValidationResult {
  valid: boolean;
  stage: ValidationStage;
  errors: string[];
  warnings: string[];
  details?: ValidationDetails;
}

export type ValidationStage =
  | 'syntax'
  | 'adr'
  | 'coverage'
  | 'types'
  | 'tests'
  | 'coherence'
  | 'complete';

export interface ValidationDetails {
  parseResult?: {
    entities: number;
    types: number;
    imports: number;
  };
  coverageResult?: {
    covered: number;
    total: number;
    uncoveredIndices: number[];
  };
  testResult?: TestResult;
}

export interface CommitInput {
  /** Entity name (new or existing) */
  entityName: string;

  /** ADR information */
  adr: ADRInput;

  /** Test source code */
  testSource?: string;

  /** test_proves mapping */
  testProves?: string[];

  /** Implementation source code */
  implementationSource?: string;
}

/**
 * Run full validation pipeline
 */
export async function validateCommit(
  storage: Storage,
  input: CommitInput,
  options: { skipTests?: boolean; cwd?: string } = {}
): Promise<ValidationResult> {
  const errors: string[] = [];
  const warnings: string[] = [];
  const details: ValidationDetails = {};

  // Stage 1: ADR Validation
  const adrValidation = validateADRInput(input.adr);
  if (!adrValidation.valid) {
    return {
      valid: false,
      stage: 'adr',
      errors: adrValidation.errors,
      warnings: []
    };
  }

  // Stage 2: Syntax Validation (if source provided)
  if (input.implementationSource) {
    const syntaxResult = validateSyntax(input.implementationSource);
    if (!syntaxResult.valid) {
      return {
        valid: false,
        stage: 'syntax',
        errors: syntaxResult.errors,
        warnings: []
      };
    }
    details.parseResult = syntaxResult.details;
  }

  if (input.testSource) {
    // For test source, we only check if it parses successfully
    // We don't require extracting entities since describe/it blocks aren't entities
    try {
      parseTypeScript(input.testSource);
    } catch (err) {
      return {
        valid: false,
        stage: 'syntax',
        errors: [`Test parse error: ${err}`],
        warnings: []
      };
    }
  }

  // Stage 3: Coverage Validation (test_proves)
  if (input.testProves && input.adr.acceptance_criteria) {
    const coverageResult = validateTestProves(
      input.adr.acceptance_criteria,
      input.testProves
    );

    if (!coverageResult.valid) {
      return {
        valid: false,
        stage: 'coverage',
        errors: coverageResult.errors,
        warnings: [],
        details: {
          coverageResult: {
            covered: 0,
            total: input.adr.acceptance_criteria.length,
            uncoveredIndices: coverageResult.errors
              .filter(e => e.startsWith('Uncovered AC'))
              .map(e => parseInt(e.match(/\[(\d+)\]/)?.[1] ?? '-1'))
              .filter(i => i >= 0)
          }
        }
      };
    }

    details.coverageResult = {
      covered: coverageResult.coverage.size,
      total: input.adr.acceptance_criteria.length,
      uncoveredIndices: []
    };
  } else if (input.testSource && !input.testProves) {
    warnings.push('Test source provided without test_proves mapping');
  }

  // Stage 4: Type Validation
  if (input.implementationSource) {
    const typeResult = validateTypes(storage, input.implementationSource);
    if (!typeResult.valid) {
      return {
        valid: false,
        stage: 'types',
        errors: typeResult.errors,
        warnings: warnings.concat(typeResult.warnings),
        details
      };
    }
    warnings.push(...typeResult.warnings);
  }

  // Stage 5: Test Execution
  if (input.testSource && !options.skipTests) {
    try {
      const testResult = await runTests(input.testSource, {
        cwd: options.cwd
      });

      details.testResult = testResult;

      if (!testResult.success) {
        return {
          valid: false,
          stage: 'tests',
          errors: testResult.failures.map(f => `${f.testName}: ${f.error}`),
          warnings,
          details
        };
      }
    } catch (err) {
      return {
        valid: false,
        stage: 'tests',
        errors: [`Test execution failed: ${err}`],
        warnings,
        details
      };
    }
  }

  // Stage 6: Coherence Check
  // For MVP, this is minimal - check entity name is valid
  const coherenceResult = validateCoherence(input);
  if (!coherenceResult.valid) {
    return {
      valid: false,
      stage: 'coherence',
      errors: coherenceResult.errors,
      warnings: warnings.concat(coherenceResult.warnings),
      details
    };
  }

  return {
    valid: true,
    stage: 'complete',
    errors: [],
    warnings,
    details
  };
}

/**
 * Validate source code syntax
 */
function validateSyntax(source: string): {
  valid: boolean;
  errors: string[];
  details?: { entities: number; types: number; imports: number };
} {
  try {
    const parseResult = parseTypeScript(source);

    // Check if any entities were found
    if (parseResult.entities.length === 0) {
      return {
        valid: false,
        errors: ['No entities found in source code']
      };
    }

    return {
      valid: true,
      errors: [],
      details: {
        entities: parseResult.entities.length,
        types: parseResult.entities.filter(e => e.kind === 'type').length,
        imports: parseResult.imports.length
      }
    };
  } catch (err) {
    return {
      valid: false,
      errors: [`Parse error: ${err}`]
    };
  }
}

/**
 * Validate types in source code
 */
function validateTypes(
  storage: Storage,
  source: string
): {
  valid: boolean;
  errors: string[];
  warnings: string[];
} {
  const errors: string[] = [];
  const warnings: string[] = [];

  try {
    const parseResult = parseTypeScript(source);
    const extraction = extractDataFlow(parseResult);

    // Check for unresolved types (warnings, not errors)
    for (const type of extraction.types) {
      if (type.kind === 'defined' && !type.id.startsWith('ts:')) {
        warnings.push(`Unresolved type: ${type.id}`);
      }
    }

    return { valid: true, errors, warnings };
  } catch (err) {
    return {
      valid: false,
      errors: [`Type extraction failed: ${err}`],
      warnings
    };
  }
}

/**
 * Validate commit coherence
 */
function validateCoherence(input: CommitInput): {
  valid: boolean;
  errors: string[];
  warnings: string[];
} {
  const errors: string[] = [];
  const warnings: string[] = [];

  // Entity name validation
  if (!input.entityName || input.entityName.trim().length === 0) {
    errors.push('Entity name is required');
  } else if (!/^[a-zA-Z_][a-zA-Z0-9_.]*$/.test(input.entityName)) {
    errors.push('Entity name must be a valid identifier (letters, numbers, dots, underscores)');
  }

  // Check AC isn't empty
  if (!input.adr.acceptance_criteria || input.adr.acceptance_criteria.length === 0) {
    errors.push('At least one acceptance criterion is required');
  }

  // Warn about missing implementation
  if (input.testSource && !input.implementationSource) {
    warnings.push('Tests provided without implementation');
  }

  return {
    valid: errors.length === 0,
    errors,
    warnings
  };
}

/**
 * Quick validation for just AC and tests (no execution)
 */
export function quickValidate(
  acceptanceCriteria: string[],
  testProves: string[]
): ValidationResult {
  const result = validateTestProves(acceptanceCriteria, testProves);

  if (!result.valid) {
    return {
      valid: false,
      stage: 'coverage',
      errors: result.errors,
      warnings: []
    };
  }

  return {
    valid: true,
    stage: 'coverage',
    errors: [],
    warnings: [],
    details: {
      coverageResult: {
        covered: result.coverage.size,
        total: acceptanceCriteria.length,
        uncoveredIndices: []
      }
    }
  };
}
