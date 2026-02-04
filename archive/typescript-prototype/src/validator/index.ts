/**
 * Validator exports for AI-VCS
 */

// test_proves validation
export {
  validateTestProves,
  suggestTestProves,
  matchesAC,
  findACMatch,
  summarizeCoverage,
  type TestProvesResult
} from './test-proves.js';

// Test runner
export {
  runTests,
  runTestFile,
  isVitestAvailable,
  generateTestWrapper,
  type TestResult,
  type TestFailure,
  type RunTestsOptions
} from './test-runner.js';

// Validation pipeline
export {
  validateCommit,
  quickValidate,
  type ValidationResult,
  type ValidationStage,
  type ValidationDetails,
  type CommitInput
} from './pipeline.js';
