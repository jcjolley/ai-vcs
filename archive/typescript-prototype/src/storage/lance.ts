/**
 * LanceDB connection and setup
 *
 * LanceDB is an embedded vector database that provides:
 * - Native vector search for semantic queries
 * - SQL-like filtering
 * - ACID transactions
 */

import * as lancedb from '@lancedb/lancedb';
import * as arrow from 'apache-arrow';
import { mkdirSync, existsSync } from 'fs';
import { join, dirname } from 'path';

export interface StorageConfig {
  /** Path to .aivcs directory */
  basePath: string;
}

export interface Storage {
  db: lancedb.Connection;
  config: StorageConfig;
  tables: {
    entities: lancedb.Table | null;
    types: lancedb.Table | null;
    relationships: lancedb.Table | null;
    adrs: lancedb.Table | null;
    chains: lancedb.Table | null;
  };
}

/**
 * Initialize LanceDB storage
 */
export async function initStorage(config: StorageConfig): Promise<Storage> {
  const lancePath = join(config.basePath, 'lance');

  // Ensure directory exists
  if (!existsSync(lancePath)) {
    mkdirSync(lancePath, { recursive: true });
  }

  const db = await lancedb.connect(lancePath);

  const storage: Storage = {
    db,
    config,
    tables: {
      entities: null,
      types: null,
      relationships: null,
      adrs: null,
      chains: null
    }
  };

  // Initialize tables
  await ensureSchemas(storage);

  return storage;
}

/**
 * Ensure all required tables exist with correct schemas
 */
async function ensureSchemas(storage: Storage): Promise<void> {
  const tableNames = await storage.db.tableNames();

  // Entities table
  if (!tableNames.includes('entities')) {
    storage.tables.entities = await createEntitiesTable(storage.db);
  } else {
    storage.tables.entities = await storage.db.openTable('entities');
  }

  // Types table
  if (!tableNames.includes('types')) {
    storage.tables.types = await createTypesTable(storage.db);
  } else {
    storage.tables.types = await storage.db.openTable('types');
  }

  // Relationships table
  if (!tableNames.includes('relationships')) {
    storage.tables.relationships = await createRelationshipsTable(storage.db);
  } else {
    storage.tables.relationships = await storage.db.openTable('relationships');
  }

  // ADRs table
  if (!tableNames.includes('adrs')) {
    storage.tables.adrs = await createADRsTable(storage.db);
  } else {
    storage.tables.adrs = await storage.db.openTable('adrs');
  }

  // Chains table
  if (!tableNames.includes('chains')) {
    storage.tables.chains = await createChainsTable(storage.db);
  } else {
    storage.tables.chains = await storage.db.openTable('chains');
  }
}

/**
 * Create entities table with embedding vector column
 *
 * LanceDB cannot infer types from null values, so we provide
 * placeholder values for all nullable columns to define the schema.
 */
async function createEntitiesTable(db: lancedb.Connection): Promise<lancedb.Table> {
  // Create with schema placeholder - must have non-null values for type inference
  const schemaEntity = {
    id: '__schema__',
    name: '__schema__',
    kind: 'function',
    parent_id: '__schema_parent__',  // Non-null for type inference
    source: '__schema_source__',     // Non-null for type inference
    state: 'DEFINED',
    embedding: new Array(384).fill(0),  // MiniLM 384-dim
    version_ns: '__schema_version__',   // Non-null for type inference
    previous_names: JSON.stringify([]),
    file_path: '__schema_path__',       // Non-null for type inference
    created_at: 0,
    modified_at: 0
  };

  const table = await db.createTable('entities', [schemaEntity]);

  // Delete the schema placeholder
  await table.delete('id = "__schema__"');

  return table;
}

/**
 * Create types table
 */
async function createTypesTable(db: lancedb.Connection): Promise<lancedb.Table> {
  const schemaType = {
    id: '__schema__',
    kind: 'primitive',
    language: '__schema_lang__',       // Non-null for type inference
    defined_by: '__schema_def__',      // Non-null for type inference
    package: '__schema_pkg__',         // Non-null for type inference
    version: '__schema_ver__',         // Non-null for type inference
    created_at: 0
  };

  const table = await db.createTable('types', [schemaType]);
  await table.delete('id = "__schema__"');

  return table;
}

/**
 * Create relationships table
 */
async function createRelationshipsTable(db: lancedb.Connection): Promise<lancedb.Table> {
  const emptyRel = {
    from_id: '__schema__',
    to_id: '__schema__',
    type: 'calls',
    metadata: JSON.stringify({})  // Stored as JSON string
  };

  const table = await db.createTable('relationships', [emptyRel]);
  await table.delete('from_id = "__schema__"');

  return table;
}

/**
 * Create ADRs table
 */
async function createADRsTable(db: lancedb.Connection): Promise<lancedb.Table> {
  const schemaADR = {
    id: '__schema__',
    entity_id: '__schema_entity__',
    chain_id: '__schema_chain__',
    acceptance_criteria: JSON.stringify([]),
    type: 'feature',
    context: '__schema_context__',         // Non-null for type inference
    alternatives: '__schema_alt__',        // Non-null for type inference
    consequences: '__schema_conseq__',     // Non-null for type inference
    root_cause: '__schema_root__',         // Non-null for type inference
    created_at: 0
  };

  const table = await db.createTable('adrs', [schemaADR]);
  await table.delete('id = "__schema__"');

  return table;
}

/**
 * Create chains table
 */
async function createChainsTable(db: lancedb.Connection): Promise<lancedb.Table> {
  const schemaChain = {
    id: '__schema__',
    type: 'transaction',
    name: '__schema_name__',
    phase: 'DEFINE',
    entities_touched: JSON.stringify([]),
    types_touched: JSON.stringify([]),
    adr_id: '__schema_adr__',              // Non-null for type inference
    started_at: 0,
    committed_at: 1,                       // Non-null (use 1 instead of null)
    base_version: 0
  };

  const table = await db.createTable('chains', [schemaChain]);
  await table.delete('id = "__schema__"');

  return table;
}

/**
 * Close storage connection
 */
export async function closeStorage(storage: Storage): Promise<void> {
  // LanceDB handles cleanup automatically
  // This is a no-op for now but provides API symmetry
}

/**
 * Get current storage version (for conflict detection)
 */
export async function getStorageVersion(storage: Storage): Promise<number> {
  // LanceDB doesn't have a built-in version number
  // Use timestamp as version proxy for MVP
  return Date.now();
}

/**
 * Check if storage is initialized
 */
export function isStorageInitialized(storage: Storage): boolean {
  return storage.tables.entities !== null &&
    storage.tables.types !== null &&
    storage.tables.relationships !== null &&
    storage.tables.adrs !== null &&
    storage.tables.chains !== null;
}
