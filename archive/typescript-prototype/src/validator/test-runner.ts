/**
 * Test runner integration (Vitest)
 *
 * Executes tests and captures results for validation pipeline.
 */

import { spawn } from 'child_process';
import { writeFileSync, unlinkSync, existsSync, mkdirSync } from 'fs';
import { join, dirname } from 'path';
import { randomUUID } from 'crypto';

export interface TestResult {
  success: boolean;
  total: number;
  passed: number;
  failed: number;
  skipped: number;
  duration: number;
  failures: TestFailure[];
  output: string;
}

export interface TestFailure {
  testName: string;
  error: string;
  stack?: string;
}

export interface RunTestsOptions {
  /** Working directory */
  cwd?: string;

  /** Timeout in milliseconds */
  timeout?: number;

  /** Test file patterns to run */
  include?: string[];

  /** Test file patterns to exclude */
  exclude?: string[];

  /** Run in watch mode (default: false) */
  watch?: boolean;
}

/**
 * Run tests using Vitest
 */
export async function runTests(
  testSource: string,
  options: RunTestsOptions = {}
): Promise<TestResult> {
  const cwd = options.cwd ?? process.cwd();
  const timeout = options.timeout ?? 30000;

  // Create temp test file
  const tempDir = join(cwd, '.aivcs', 'temp');
  if (!existsSync(tempDir)) {
    mkdirSync(tempDir, { recursive: true });
  }

  const testFileName = `test_${randomUUID()}.test.ts`;
  const testFilePath = join(tempDir, testFileName);

  try {
    // Write test source to temp file
    writeFileSync(testFilePath, testSource);

    // Run vitest
    const result = await executeVitest(testFilePath, {
      cwd,
      timeout,
      watch: options.watch
    });

    return result;
  } finally {
    // Clean up temp file
    if (existsSync(testFilePath)) {
      unlinkSync(testFilePath);
    }
  }
}

/**
 * Run tests from an existing file
 */
export async function runTestFile(
  testFilePath: string,
  options: RunTestsOptions = {}
): Promise<TestResult> {
  const cwd = options.cwd ?? dirname(testFilePath);
  const timeout = options.timeout ?? 30000;

  return executeVitest(testFilePath, {
    cwd,
    timeout,
    watch: options.watch
  });
}

/**
 * Execute vitest and parse results
 */
async function executeVitest(
  testFile: string,
  options: {
    cwd: string;
    timeout: number;
    watch?: boolean;
  }
): Promise<TestResult> {
  return new Promise((resolve) => {
    const args = [
      'vitest',
      'run',
      '--reporter=json',
      testFile
    ];

    if (!options.watch) {
      args.push('--no-watch');
    }

    const proc = spawn('npx', args, {
      cwd: options.cwd,
      shell: true,
      timeout: options.timeout
    });

    let stdout = '';
    let stderr = '';

    proc.stdout?.on('data', (data) => {
      stdout += data.toString();
    });

    proc.stderr?.on('data', (data) => {
      stderr += data.toString();
    });

    proc.on('close', (code) => {
      const result = parseVitestOutput(stdout, stderr, code ?? 0);
      resolve(result);
    });

    proc.on('error', (err) => {
      resolve({
        success: false,
        total: 0,
        passed: 0,
        failed: 1,
        skipped: 0,
        duration: 0,
        failures: [{
          testName: 'Test execution',
          error: err.message
        }],
        output: stderr || err.message
      });
    });
  });
}

/**
 * Parse vitest JSON output
 */
function parseVitestOutput(
  stdout: string,
  stderr: string,
  exitCode: number
): TestResult {
  // Default result
  const result: TestResult = {
    success: exitCode === 0,
    total: 0,
    passed: 0,
    failed: 0,
    skipped: 0,
    duration: 0,
    failures: [],
    output: stdout + stderr
  };

  // Try to parse JSON output
  try {
    // Find JSON in output (vitest outputs other text too)
    const jsonMatch = stdout.match(/\{[\s\S]*"testResults"[\s\S]*\}/);
    if (jsonMatch) {
      const json = JSON.parse(jsonMatch[0]);

      result.total = json.numTotalTests ?? 0;
      result.passed = json.numPassedTests ?? 0;
      result.failed = json.numFailedTests ?? 0;
      result.skipped = json.numPendingTests ?? 0;
      result.success = result.failed === 0;

      // Extract failures
      if (json.testResults) {
        for (const file of json.testResults) {
          for (const test of file.assertionResults ?? []) {
            if (test.status === 'failed') {
              result.failures.push({
                testName: test.fullName ?? test.title ?? 'Unknown test',
                error: test.failureMessages?.join('\n') ?? 'Test failed',
                stack: test.failureDetails?.[0]?.stack
              });
            }
          }
        }
      }
    }
  } catch {
    // If parsing fails, try to extract info from text output
    const passMatch = stdout.match(/(\d+) passed/);
    const failMatch = stdout.match(/(\d+) failed/);
    const skipMatch = stdout.match(/(\d+) skipped/);

    if (passMatch) result.passed = parseInt(passMatch[1]);
    if (failMatch) result.failed = parseInt(failMatch[1]);
    if (skipMatch) result.skipped = parseInt(skipMatch[1]);

    result.total = result.passed + result.failed + result.skipped;
    result.success = result.failed === 0 && result.total > 0;

    // Extract failure info from stderr
    if (stderr) {
      result.failures.push({
        testName: 'Test suite',
        error: stderr.slice(0, 500)
      });
    }
  }

  return result;
}

/**
 * Check if vitest is available in the project
 */
export async function isVitestAvailable(cwd: string = process.cwd()): Promise<boolean> {
  return new Promise((resolve) => {
    const proc = spawn('npx', ['vitest', '--version'], {
      cwd,
      shell: true
    });

    proc.on('close', (code) => {
      resolve(code === 0);
    });

    proc.on('error', () => {
      resolve(false);
    });
  });
}

/**
 * Generate a test wrapper that imports the entity under test
 */
export function generateTestWrapper(
  entityName: string,
  entityPath: string,
  testSource: string
): string {
  return `
import { describe, it, expect, vi } from 'vitest';
import { ${entityName} } from '${entityPath}';

${testSource}
`;
}
