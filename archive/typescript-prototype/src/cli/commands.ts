/**
 * CLI Commands for AI-VCS
 *
 * Human-friendly interface for version control operations.
 */

import { Command } from 'commander';
import { join } from 'path';
import { existsSync, mkdirSync, writeFileSync } from 'fs';
import type { Storage } from '../storage/lance.js';
import { initStorage, closeStorage } from '../storage/lance.js';
import { listEntities, getEntityByName, getEntityById } from '../storage/entities.js';
import { listChains, getActiveChains } from '../storage/chains.js';
import { getLatestADR } from '../storage/adrs.js';
import { commit, type CommitInput } from '../transaction/commit.js';
import { whatIf } from '../graph/impact.js';
import { renderEntities } from '../renderer/render.js';
import { startServer } from '../mcp/server.js';

const DEFAULT_AIVCS_DIR = '.aivcs';

/**
 * Get storage for a project
 */
async function getStorage(cwd: string): Promise<Storage> {
  const aivcsPath = join(cwd, DEFAULT_AIVCS_DIR);

  if (!existsSync(aivcsPath)) {
    throw new Error(`Not an AI-VCS project: ${cwd}\nRun 'aivcs init' first.`);
  }

  return initStorage({ basePath: aivcsPath });
}

/**
 * Create the main program
 */
export function createProgram(): Command {
  const program = new Command();

  program
    .name('aivcs')
    .description('AI-native Version Control System')
    .version('0.1.0');

  // Init command
  program
    .command('init [path]')
    .description('Initialize a new AI-VCS project')
    .action(async (path?: string) => {
      const projectPath = path ? join(process.cwd(), path) : process.cwd();
      const aivcsPath = join(projectPath, DEFAULT_AIVCS_DIR);

      if (existsSync(aivcsPath)) {
        console.log(`AI-VCS already initialized at ${projectPath}`);
        return;
      }

      // Create directory structure
      mkdirSync(aivcsPath, { recursive: true });

      // Initialize storage
      const storage = await initStorage({ basePath: aivcsPath });
      await closeStorage(storage);

      // Create config file
      const configPath = join(aivcsPath, 'config.json');
      writeFileSync(configPath, JSON.stringify({
        version: '0.1.0',
        language: 'typescript',
        sourceRoot: 'src'
      }, null, 2));

      console.log(`Initialized AI-VCS project at ${projectPath}`);
    });

  // List entities command
  program
    .command('list')
    .description('List all entities')
    .option('-k, --kind <kind>', 'Filter by kind (function, class, type, etc.)')
    .option('-s, --state <state>', 'Filter by state (DEFINED, IMPLEMENTED, etc.)')
    .option('-l, --limit <n>', 'Limit results', parseInt)
    .action(async (options) => {
      const storage = await getStorage(process.cwd());

      try {
        const entities = await listEntities(storage, {
          kind: options.kind,
          state: options.state,
          limit: options.limit
        });

        if (entities.length === 0) {
          console.log('No entities found');
          return;
        }

        console.log(`\nFound ${entities.length} entities:\n`);

        for (const entity of entities) {
          console.log(`  ${entity.name}`);
          console.log(`    Kind: ${entity.kind}  State: ${entity.state}`);
          console.log(`    ID: ${entity.id}`);
          console.log('');
        }
      } finally {
        await closeStorage(storage);
      }
    });

  // Get entity command
  program
    .command('get <name>')
    .description('Get entity details')
    .option('--id', 'Treat argument as ID instead of name')
    .action(async (name: string, options) => {
      const storage = await getStorage(process.cwd());

      try {
        const entity = options.id
          ? await getEntityById(storage, name)
          : await getEntityByName(storage, name);

        if (!entity) {
          console.error(`Entity not found: ${name}`);
          process.exit(1);
        }

        console.log(`\n${entity.name}`);
        console.log(`  Kind: ${entity.kind}`);
        console.log(`  State: ${entity.state}`);
        console.log(`  ID: ${entity.id}`);

        if (entity.previous_names.length > 0) {
          console.log(`  Previous names: ${entity.previous_names.join(', ')}`);
        }

        // Get ADR
        const adr = await getLatestADR(storage, entity.id);
        if (adr) {
          console.log(`\n  Acceptance Criteria:`);
          adr.acceptance_criteria.forEach((ac, i) => {
            console.log(`    ${i + 1}. ${ac}`);
          });

          if (adr.context) {
            console.log(`\n  Context: ${adr.context}`);
          }
        }

        if (entity.source) {
          console.log(`\n  Source:\n`);
          entity.source.split('\n').forEach(line => {
            console.log(`    ${line}`);
          });
        }
      } finally {
        await closeStorage(storage);
      }
    });

  // Commit command
  program
    .command('commit <name>')
    .description('Commit an entity')
    .requiredOption('--ac <criteria...>', 'Acceptance criteria')
    .option('--type <type>', 'Change type (feature, bugfix, refactor)', 'feature')
    .option('--context <context>', 'Why this change is being made')
    .option('--test <file>', 'Test file path')
    .option('--impl <file>', 'Implementation file path')
    .option('--skip-tests', 'Skip test execution')
    .action(async (name: string, options) => {
      const storage = await getStorage(process.cwd());

      try {
        const input: CommitInput = {
          entityName: name,
          adr: {
            entity_id: '',
            chain_id: '',
            type: options.type,
            acceptance_criteria: options.ac,
            context: options.context
          }
        };

        // Read test file if provided
        if (options.test) {
          const { readFileSync } = await import('fs');
          input.testSource = readFileSync(options.test, 'utf-8');
        }

        // Read implementation file if provided
        if (options.impl) {
          const { readFileSync } = await import('fs');
          input.implementationSource = readFileSync(options.impl, 'utf-8');
        }

        const result = await commit(storage, input, {
          skipTests: options.skipTests
        });

        if (result.success) {
          console.log(`\n✓ Committed: ${name}`);
          console.log(`  Entity ID: ${result.entity?.id}`);
          console.log(`  Chain ID: ${result.chain.id}`);

          if (result.validationWarnings?.length) {
            console.log(`\n  Warnings:`);
            result.validationWarnings.forEach(w => console.log(`    - ${w}`));
          }
        } else {
          console.error(`\n✗ Commit failed:`);
          result.errors.forEach(e => console.error(`  - ${e}`));
          process.exit(1);
        }
      } finally {
        await closeStorage(storage);
      }
    });

  // Status command
  program
    .command('status')
    .description('Show project status')
    .action(async () => {
      const storage = await getStorage(process.cwd());

      try {
        const entities = await listEntities(storage);
        const activeChains = await getActiveChains(storage);

        console.log(`\nAI-VCS Project Status`);
        console.log(`======================\n`);

        console.log(`Entities: ${entities.length}`);

        // Group by state
        const byState = entities.reduce((acc, e) => {
          acc[e.state] = (acc[e.state] || 0) + 1;
          return acc;
        }, {} as Record<string, number>);

        for (const [state, count] of Object.entries(byState)) {
          console.log(`  ${state}: ${count}`);
        }

        if (activeChains.length > 0) {
          console.log(`\nActive transactions: ${activeChains.length}`);
          for (const chain of activeChains) {
            console.log(`  - ${chain.name} (${chain.phase})`);
          }
        }
      } finally {
        await closeStorage(storage);
      }
    });

  // Impact analysis command
  program
    .command('whatif <entity>')
    .description('Analyze impact of proposed changes to an entity')
    .requiredOption('--source <file>', 'File containing proposed source code')
    .option('--depth <n>', 'Analysis depth', parseInt, 3)
    .action(async (entityRef: string, options) => {
      const storage = await getStorage(process.cwd());

      try {
        // Read proposed source
        const { readFileSync } = await import('fs');
        let proposedSource: string;
        try {
          proposedSource = readFileSync(options.source, 'utf-8');
        } catch {
          console.error(`Could not read source file: ${options.source}`);
          process.exit(1);
        }

        const impact = await whatIf(storage, entityRef, proposedSource, {
          includeTransitive: true,
          includeTransitiveDepth: options.depth
        });

        console.log(`\nImpact Analysis`);
        console.log(`===============`);
        console.log(`\n${impact.analysisSummary}\n`);

        if (impact.contractChanges.length > 0) {
          console.log(`Contract changes (${impact.contractChanges.length}):`);
          impact.contractChanges.forEach(c => {
            const breaking = c.breaking ? ' [BREAKING]' : '';
            console.log(`  - ${c.type}${breaking}`);
            if (c.details.from) {
              console.log(`      from: ${c.details.from.label || ''} ${c.details.from.type}`);
            }
            if (c.details.to) {
              console.log(`      to: ${c.details.to.label || ''} ${c.details.to.type}`);
            }
          });
        }

        if (impact.affectedEntities.length > 0) {
          console.log(`\nAffected entities (${impact.affectedEntities.length}):`);
          impact.affectedEntities.slice(0, 10).forEach(a => {
            const fix = a.autoFixable ? ' [auto-fixable]' : '';
            console.log(`  - ${a.entityName} (${a.changeRequired})${fix}`);
            console.log(`      ${a.reason}`);
          });
          if (impact.affectedEntities.length > 10) {
            console.log(`  ... and ${impact.affectedEntities.length - 10} more`);
          }
        }

        if (impact.testImplications.length > 0) {
          console.log(`\nTest implications (${impact.testImplications.length}):`);
          impact.testImplications.forEach(t => {
            const status = t.stillValid ? '✓' : '✗';
            console.log(`  ${status} ${t.testName}`);
            if (t.reason) {
              console.log(`      ${t.reason}`);
            }
          });
        }

        if (impact.breakingChanges.length > 0) {
          console.log(`\n⚠ Breaking changes:`);
          impact.breakingChanges.forEach(b => {
            console.log(`  - [${b.severity}] ${b.description} (affects ${b.affectedCount})`);
          });
        }

        if (impact.suggestions.length > 0) {
          console.log(`\nSuggestions:`);
          impact.suggestions.forEach(s => {
            console.log(`  • ${s}`);
          });
        }
      } finally {
        await closeStorage(storage);
      }
    });

  // Render command
  program
    .command('render [entities...]')
    .description('Render entities to files')
    .option('-o, --output <path>', 'Output directory')
    .option('-w, --write', 'Write files to disk')
    .action(async (entityNames: string[], options) => {
      const storage = await getStorage(process.cwd());

      try {
        let entityIds: string[];

        if (entityNames.length === 0) {
          // Render all entities
          const all = await listEntities(storage);
          entityIds = all.map(e => e.id);
        } else {
          // Resolve entity names to IDs
          entityIds = [];
          for (const name of entityNames) {
            let entity = await getEntityById(storage, name);
            if (!entity) {
              entity = await getEntityByName(storage, name);
            }
            if (entity) {
              entityIds.push(entity.id);
            } else {
              console.warn(`Entity not found: ${name}`);
            }
          }
        }

        if (entityIds.length === 0) {
          console.log('No entities to render');
          return;
        }

        const results = await renderEntities(storage, entityIds, {
          basePath: options.output,
          write: options.write
        });

        console.log(`\nRendered ${results.length} files:\n`);

        for (const result of results) {
          console.log(`  ${result.path}`);
          console.log(`    Entities: ${result.entities.length}`);

          if (!options.write) {
            console.log(`    Content preview:`);
            const preview = result.content.split('\n').slice(0, 5).join('\n');
            preview.split('\n').forEach(line => {
              console.log(`      ${line}`);
            });
            if (result.content.split('\n').length > 5) {
              console.log(`      ...`);
            }
          } else {
            console.log(`    Written to: ${options.output}/${result.path}`);
          }
          console.log('');
        }
      } finally {
        await closeStorage(storage);
      }
    });

  // MCP server command
  program
    .command('mcp')
    .description('Start MCP server for AI agent integration')
    .action(async () => {
      const aivcsPath = join(process.cwd(), DEFAULT_AIVCS_DIR);

      if (!existsSync(aivcsPath)) {
        console.error(`Not an AI-VCS project. Run 'aivcs init' first.`);
        process.exit(1);
      }

      console.error('Starting AI-VCS MCP server...');
      await startServer(aivcsPath);
    });

  return program;
}

/**
 * Run the CLI
 */
export async function run(): Promise<void> {
  const program = createProgram();
  await program.parseAsync(process.argv);
}
