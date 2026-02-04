# AI-VCS Rust Rewrite: Design Document

**Author:** Bill (with Jolley)
**Date:** 2026-02-03
**Status:** Planning
**Prototype Location:** `/home/josh/ai-vcs` (TypeScript, ~3,500 LOC)

---

## North Star

**Build a working system with TypeScript first. When adding Rust as the second language (Phase 8), let the actual differences drive the trait design — don't over-engineer abstractions before you have two concrete implementations to compare.**

The traits (`LanguageParser`, `LanguageRenderer`, `TestRunner`) are sketched now but intentionally minimal. They will be refined in Phase 8 when real Rust parsing reveals which abstractions are load-bearing and which are premature. Until then, it's fine for the TypeScript implementation to have language-specific details that haven't been generalized yet.

---

## What AI-VCS Is

An **entity-first version control system** where:
- The source of truth is semantic entities (functions, classes, types, tests), not files
- Entities live in a typed graph with rich relationships
- **The graph is the only write authority** — all edits go through the graph, never through files
- Files are **derived views** that may be deleted and regenerated at any time
- External file edits do not update the graph unless explicitly ingested
- Every change requires an ADR with acceptance criteria
- Workflow is enforced: DEFINE (ADR) → SPECIFY (tests) → IMPLEMENT → COMMIT
- AI agents interact via MCP tools, humans via CLI

---

## File Pipeline: Graph-First, Render-Rarely

### Philosophy

AI-VCS is entity-first, but that does not mean files are constantly re-rendered. The graph remains the only write authority. Files are derived views used for external tools (test runners, compilers, linters) and can be deleted and regenerated at any time.

Rendering is rare. The system materializes files to disk only when required for testing, building, committing, or explicit request. Between those moments, AI agents work purely at the graph level — creating entities, updating source, defining relationships. No file I/O needed.

External edits (a human editing a file on disk) never update the graph automatically. They must be explicitly ingested, and ingested changes carry lower confidence by default.

### Definitions

- **Graph:** The authoritative store of entities, relationships, ADRs, and snapshots.
- **Snapshot:** The rendered content of a file, cached in storage. Derived from the graph.
- **Materialized file:** A snapshot written to disk for external tools to consume.
- **Drift:** A materialized file whose content no longer matches its snapshot hash (someone edited the file outside AI-VCS).

### File States

```
missing ──────► snapshot_only ──────► materialized
                     ▲                     │
                     │                     ▼
                     └──────────────── drifted
                                          │
                                          ▼
                                   (ingest to resolve)
```

| State | Snapshot exists? | File on disk? | Hashes match? | Actions available |
|-------|-----------------|---------------|---------------|-------------------|
| `missing` | no | no | n/a | render |
| `snapshot_only` | yes | no | n/a | materialize, render |
| `materialized` | yes | yes | yes | patch, render, materialize |
| `drifted` | yes | yes | no | ingest (must resolve before commit) |

### Lifecycle

1. **Graph-only stage** — AI creates/edits entities and relationships. No files exist on disk. No files are needed.

2. **First render** — Triggered by `aivcs_render`, test execution, build, or commit. The renderer assembles file content from entities, caches it as a snapshot, optionally writes to disk.

3. **Subsequent edits** — AI patches entity source via `aivcs_patch`. The snapshot is invalidated (state → `missing`). On next materialization trigger, a fresh render produces the new snapshot.

4. **Drift detection** — If a materialized file is modified externally, the hash won't match the snapshot. The file is marked `drifted`. Commit is blocked until the drift is resolved via `aivcs_ingest` or the file is re-materialized (overwriting the external edit).

### Materialization Rules

Files are materialized to disk **only** when:
1. `aivcs render --materialize` (explicit request)
2. `aivcs commit` (tests need runnable files)
3. `aivcs test` (test runner needs files on disk)
4. `aivcs build` (compiler needs files on disk)

Materialization **never** updates the graph. It is a one-way operation: graph → disk.

### File Preamble

Real files contain content that doesn't belong to any entity: shebangs (`#!/usr/bin/env node`), license headers, file-level directives (`// @ts-nocheck`, `#![allow(dead_code)]`), module-level doc comments (`//! This module handles auth`), and code-gen markers (`// @generated`).

This content is captured as the **file preamble** — everything before the first entity in the file. The preamble is stored on the snapshot and preserved across re-renders. The renderer outputs: `preamble → imports → entities`.

When ingesting a file for the first time, the parser extracts the preamble by taking all content before the first entity's start position.

### Orphan Comment Attachment

Comments between entities that aren't part of any entity's tree-sitter node (orphan comments) are attached to the **following** entity as `leading_comments`. If no following entity exists, they're attached to the **preceding** entity as `trailing_comments`.

This means the renderer can reconstruct inter-entity spacing and comments without a span index. The entity's rendered output is: `{leading_comments}\n{source}\n{trailing_comments}`.

### Deferred: Span-Based Patching (Future Optimization)

The MVP re-renders entire files when snapshots are invalidated. This is correct and simple — most files have <20 entities, and re-rendering is sub-millisecond.

When profiling shows re-rendering is a bottleneck (large generated files, high-frequency edits), the upgrade path is span-based patching:
- Each entity stores a byte range (`source_span`) in the snapshot
- Edits replace only the changed span and update downstream offsets
- Only the changed region is reparsed and re-anchored

This is an optimization, not a prerequisite. The snapshot/materialization infrastructure supports it — the span index is an additive layer on top of snapshots.

### Deferred: Comment Placement Constraints (Future)

The MVP treats comments as opaque text in `leading_comments`, `source`, and `trailing_comments`. A future phase adds constraint metadata:
- `placement`: `file_header`, `next_line`, `inline`, `trailing`, `doc`
- `constraint`: `must_be_top`, `must_be_adjacent`, `must_be_same_line`
- Constraint violations block edits or require explicit override with confidence downgrade

### Deferred: Confidence and Provenance (Future)

A future phase adds edit-level metadata:
- `provenance`: who/what made the edit (agent ID, ingest, manual)
- `confidence`: how reliable is this edit (high for agent edits, low for ingest without review)
- Policy enforcement: low-confidence changes can be blocked or require approval

---

## What Worked (Keep These)

### 1. Entity-Relationship-Type Data Model
The trinity of Entity, TypeNode, and Relationship is the core innovation. Entities have:
- ULID with type prefix (`ent_`, `tx_`, `adr_`)
- State machine: `DEFINED → SPECIFIED → IMPLEMENTED → FAILING → DEPRECATED`
- 384-dim embedding vectors for semantic search
- Rename history (`previous_names`)
- Explicit file path overrides
- `EntityWithContext` enrichment pattern (base entity + optional relationship decoration)

### 2. Types as First-Class Graph Nodes
Types aren't strings — they're `TypeNode` graph nodes with:
- `kind`: primitive, defined, parameterized, structural, external, union, intersection
- `language` tag (key for multi-language)
- Package/version for externals
- Graph edges: `generic_of`, `type_param`, `union_of`, `intersection_of`, `field_of`

### 3. ADR-Driven Development
- ADR with acceptance criteria is mandatory before any change
- `test_proves` prefix-matching validates that tests actually cover the spec
- Chain state machine enforces workflow discipline

### 4. Impact Analysis (whatIf)
The killer feature. Diffs current vs. proposed function signatures:
- Identifies contract changes (param added/removed/modified, return type changed, throws)
- Traverses callers via graph
- Classifies breaking vs. non-breaking
- Suggests auto-fixable changes
- Calculates risk score

### 5. MCP-First Design
11 tools covering the full surface area: `get`, `search`, `whatIf`, `patch`, `commit`, `history`, `render`, `ingest`, `status`, `entity`, `abandon`

### 6. Transaction + Rollback
TransactionContext tracks created entities, relationships, and original states for rollback. Savepoints and partial rollback are good primitives.

### 7. Relationship Type System
16 relationship types across three categories:
- Entity → Entity: calls, implements, tested_by, contains, imports, documents, exports
- Entity → Type: consumes, produces, throws, defines
- Type → Type: generic_of, type_param, union_of, intersection_of, field_of

### 8. Graph Traversal Engine
DFS traversal with configurable depth, direction (incoming/outgoing/both), relationship type filtering. Used by whatIf, callers, callees, type usage analysis.

---

## What Didn't Work (Fix These)

### 1. SQL Injection Everywhere (Critical)
Every query uses unparameterized string interpolation:
```typescript
.where(`id = '${id}'`)
```
**Fix:** Parameterized queries from day one. Use `rusqlite` with `?` params.

### 2. LanceDB Is Wrong for Structured Data
LanceDB is a vector DB being used as a general CRUD store. Symptoms:
- No native update (delete + re-add, non-atomic)
- No pagination support
- No LIKE/text search (loads all rows, filters in memory)
- Schema hack: insert `__schema__` row then delete it
- `getStorageVersion()` returns `Date.now()` as fake version
- No real transactions

**Fix:** SQLite for structured data, brute-force cosine similarity for embeddings. See *SQLite Schema* and *Resolved Decisions #2*.

### 3. TypeScript Parser Deeply Embedded
Type extraction hardcodes TS conventions (`ts:` prefix, `[]` array shorthand, capitalized primitives). `parseTypeString` only handles `|`, `&`, `<>`.

**Fix:** `LanguageParser` trait with per-language tree-sitter impls. See *Parser Extraction Specifics*.

### 4. In-Memory Filtering for Non-Vector Search
`searchADRs`, `searchTypes`, `getChainsForEntity` all do `listAll(limit: 1000).filter()`.

**Fix:** Proper indexed SQL queries. See *SQLite Schema* (indexes on every filter column).

### 5. Sequential Embedding Generation
`generateEmbeddings` loops one-by-one. Model warmup latency on first use.

**Fix:** Batch embedding via `ort` (ONNX Runtime) with pluggable `EmbeddingBackend` trait. See *Resolved Decisions #4*.

### 6. TypeScript-Only Renderer
Assumes `.ts` extensions, `export` keyword, `import {}` syntax.

**Fix:** `LanguageRenderer` trait per language, dispatched by file extension. See *Language Detection and Parser Dispatch*.

### 7. No Version History
Despite being a "VCS," there are no previous versions of entities. `modified_at` but no snapshots.

**Fix:** `entity_snapshots` table, append-only, keyed by chain. See *SQLite Schema*.

### 8. Vitest-Only Test Runner
Writes temp files, shells out to `npx vitest`, regex-parses JSON.

**Fix:** `TestRunner` trait with per-language adapters. `test_command` configured in `config.toml`. See *Project Initialization*.

### 9. No Bidirectional File Sync
One-way: entity → file. No detection of file changes on disk.

**Fix:** Drift detection + `aivcs ingest` pipeline in Phase 6 and Phase 9. No automatic file watcher — ingest is explicit (graph-first principle).

### 10. Sequential Bulk Operations
`createRelationships` and `batchCommit` loop and await each one.

**Fix:** Batch inserts in single SQL transactions. `rusqlite` supports this natively.

---

## Prototype File Reference

For anyone picking this up, the TypeScript prototype source is at `/home/josh/ai-vcs/src/`:

| Module | Files | Key Logic |
|--------|-------|-----------|
| `types/` | entity.ts, relationship.ts, chain.ts, adr.ts, type-node.ts | Data model, state machines, validation |
| `storage/` | lance.ts, entities.ts, relationships.ts, chains.ts, adrs.ts, types.ts | All CRUD ops (patterns to port, queries to fix) |
| `parser/` | typescript.ts, extract.ts, embedding.ts | Tree-sitter parsing, data flow extraction |
| `graph/` | engine.ts, impact.ts | Traversal, whatIf analysis |
| `renderer/` | render.ts, path.ts | File rendering, path inference |
| `transaction/` | manager.ts, commit.ts, rollback.ts | Pipeline, rollback |
| `validator/` | pipeline.ts, test-proves.ts, test-runner.ts | Multi-stage validation |
| `mcp/` | server.ts, tools/*.ts | MCP server, 7 tool handlers |
| `cli/` | commands.ts | CLI commands |

---

## Rust Architecture

```
aivcs/
├── Cargo.toml              # Workspace root
├── crates/
│   ├── aivcs-core/          # Library crate — all domain logic
│   │   ├── src/
│   │   │   ├── model/       # Entity, TypeNode, Relationship, ADR, Chain (serde structs)
│   │   │   ├── storage/     # trait Storage + SQLite impl + vector index
│   │   │   ├── parser/      # trait LanguageParser + tree-sitter impls
│   │   │   ├── graph/       # Traversal, impact analysis (whatIf)
│   │   │   ├── renderer/    # trait LanguageRenderer + impls
│   │   │   ├── transaction/ # Pipeline, rollback, conflict detection
│   │   │   ├── validator/   # Pipeline stages
│   │   │   └── embedding/   # trait EmbeddingBackend + ONNX impl
│   │   └── Cargo.toml
│   ├── aivcs-mcp/           # MCP server binary
│   │   └── Cargo.toml
│   └── aivcs-cli/           # CLI binary
│       └── Cargo.toml
└── README.md
```

### Rust Data Model

These are the core structs that map to the SQLite schema. All domain types live in `aivcs-core/src/model/`.

```rust
use serde::{Deserialize, Serialize};

// --- Enums ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Function,
    Class,
    Module,
    Method,
    Type,
    Test,
    Macro,       // macro_rules! in Rust, macro definitions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityState {
    Defined,
    Specified,
    Implemented,
    Failing,
    Deprecated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipType {
    // Entity → Entity
    Calls, Implements, TestedBy, Contains, Imports, Documents, Exports,
    // Entity → Type
    Consumes, Produces, Throws, Defines,
    // Type → Type
    GenericOf, TypeParam, UnionOf, IntersectionOf, FieldOf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    Primitive, Defined, Parameterized, Structural, External, Union, Intersection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChainPhase {
    Define, Specify, Implement, Committed, Abandoned, Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainType {
    Transaction, Propagation, Exploration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdrType {
    Feature, Bugfix, Refactor, Typo, Test, Docs,
}

// --- Core domain structs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub kind: EntityKind,
    pub parent_id: Option<String>,
    pub source: Option<String>,
    pub state: EntityState,
    pub version_ns: Option<String>,
    pub file_path: Option<String>,
    pub leading_comments: Option<String>,        // Orphan comments before this entity (not part of its AST node)
    pub trailing_comments: Option<String>,       // Orphan comments after this entity (only if last in file)
    pub created_at: i64,
    pub modified_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityInput {
    pub name: String,
    pub kind: EntityKind,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub version_ns: Option<String>,
}

/// Fields that can be updated on an entity. All Optional — only set fields are applied.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntityUpdate {
    pub name: Option<String>,
    pub kind: Option<EntityKind>,
    pub parent_id: Option<Option<String>>,   // Option<Option<>> to distinguish "set null" from "don't change"
    pub source: Option<Option<String>>,
    pub state: Option<EntityState>,
    pub version_ns: Option<Option<String>>,
    pub file_path: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeNode {
    pub id: String,
    pub kind: TypeKind,
    pub language: Option<String>,
    pub defined_by: Option<String>,
    pub package: Option<String>,
    pub version: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relationship {
    pub from_id: String,
    pub to_id: String,
    #[serde(rename = "type")]
    pub rel_type: RelationshipType,
    #[serde(default)]
    pub ordinal: i32,                            // Disambiguates multi-edges (e.g., two params of same type)
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chain {
    pub id: String,
    #[serde(rename = "type")]
    pub chain_type: ChainType,
    pub name: String,
    pub phase: ChainPhase,
    pub adr_id: Option<String>,
    pub started_at: i64,
    pub committed_at: Option<i64>,
    pub base_version: i64,
    pub committed_version: Option<i64>,         // Set to new storage_meta.version at commit time
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Adr {
    pub id: String,
    pub entity_id: String,
    pub chain_id: String,
    pub acceptance_criteria: Vec<String>,     // Loaded from adr_acceptance_criteria table
    #[serde(rename = "type")]
    pub adr_type: AdrType,
    pub context: Option<String>,
    pub alternatives: Option<Vec<Alternative>>,  // Loaded from adr_alternatives table
    pub consequences: Option<Vec<String>>,       // Loaded from adr_consequences table
    pub root_cause: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alternative {
    pub option: String,
    pub rejected: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntitySnapshot {
    pub id: String,
    pub entity_id: String,
    pub chain_id: String,
    pub name: String,
    pub kind: EntityKind,
    pub state: EntityState,
    pub source: Option<String>,
    pub file_path: Option<String>,
    pub version_ns: Option<String>,
    pub snapshot_at: i64,
    // NOTE: Relationships/types not snapshotted. See schema comment.
}

// --- Parser output types ---

#[derive(Debug, Clone)]
pub struct ParseResult {
    pub entities: Vec<ParsedEntity>,
    pub imports: Vec<ImportInfo>,
    pub exports: Vec<ExportInfo>,
}

#[derive(Debug, Clone)]
pub struct ParsedEntity {
    pub name: String,
    pub kind: EntityKind,
    pub start_line: u32,
    pub end_line: u32,
    pub source: String,
    pub signature: Option<FunctionSignature>,
    pub type_definition: Option<TypeDefinition>,
    pub children: Vec<ParsedEntity>,
}

#[derive(Debug, Clone)]
pub struct FunctionSignature {
    pub parameters: Vec<ParameterInfo>,
    pub return_type: Option<String>,
    pub is_async: bool,
    pub throws: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ParameterInfo {
    pub name: String,
    pub type_name: String,
    pub optional: bool,
    pub index: u32,
}

#[derive(Debug, Clone)]
pub struct TypeDefinition {
    pub name: String,
    pub kind: String,     // "interface" | "type" | "class"
    pub source: String,
    // NOTE: "enum" is deferred — TypeScript enum extraction is not in the Phase 2
    // entity boundary table. Add enum_declaration to boundaries when supported.
}

#[derive(Debug, Clone)]
pub struct ImportInfo {
    pub source: String,
    pub names: Vec<String>,
    pub is_default: bool,
    pub is_namespace: bool,
}

#[derive(Debug, Clone)]
pub struct ExportInfo {
    pub name: String,
    pub is_default: bool,
}

// --- Data flow extraction output ---

#[derive(Debug, Clone)]
pub struct ExtractionResult {
    pub entities: Vec<ParsedEntity>,
    pub types: Vec<TypeNode>,
    pub relationships: Vec<Relationship>,
}

// --- Transaction context ---

#[derive(Debug, Clone)]
pub struct TransactionContext {
    pub chain: Chain,
    pub created_entities: Vec<String>,
    pub created_relationships: Vec<RelationshipKey>,
    pub created_adr: Option<String>,
    pub original_entities: HashMap<String, Entity>,  // ID → pre-modification state
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RelationshipKey {
    pub from_id: String,
    pub to_id: String,
    pub rel_type: RelationshipType,
    pub ordinal: i32,
}
```

Note: `Adr.acceptance_criteria`, `Adr.alternatives`, and `Adr.consequences` are stored as normalized child tables in SQLite but assembled into Vec fields when loaded. The storage layer handles the join.

### Key Traits (Discover, Don't Over-Design)

Start with concrete TypeScript + Rust implementations, extract these traits from real code:

```rust
// These are SKETCHES — refine after building two implementations

trait LanguageParser {
    /// Parse source code into entities. `file_path` is required for qualified
    /// naming (e.g., "src/auth/login.ts" → module "auth.login" → entity "auth.login.foo").
    fn parse(&self, source: &str, file_path: &Path) -> ParseResult;
    fn extract_data_flow(&self, result: &ParseResult) -> ExtractionResult;
    fn language_id(&self) -> &str;
    /// Return primitive type nodes to seed at init.
    fn primitive_types(&self) -> Vec<TypeNode>;
}

/// Map from import path to list of imported names.
/// e.g., {"./types": ["User", "Credentials"], "../util": ["hash"]}
type ImportMap = HashMap<String, Vec<String>>;

trait LanguageRenderer {
    fn render_file(&self, entities: &[Entity], imports: &ImportMap) -> String;
    fn infer_file_path(&self, entity: &Entity, config: &ProjectConfig) -> PathBuf;
    fn language_id(&self) -> &str;
}

trait Storage {
    // Entity CRUD
    fn create_entity(&self, input: EntityInput) -> Result<Entity>;
    fn get_entity(&self, id: &str) -> Result<Option<Entity>>;
    fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity>;
    fn delete_entity(&self, id: &str) -> Result<bool>;
    fn search_entities(&self, embedding: &[f32], limit: usize) -> Result<Vec<(Entity, f32)>>;
    // ... relationships, types, ADRs, chains
}

trait EmbeddingBackend {
    fn generate(&self, text: &str) -> Result<Vec<f32>>;
    fn generate_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;
    fn dimension(&self) -> usize;
}

trait TestRunner {
    /// Write test source to a temp file in cwd, execute the configured test_command,
    /// parse results. The runner owns the temp file lifecycle.
    fn run_test_source(&self, source: &str, cwd: &Path) -> Result<TestResult>;
    /// Run tests in an existing file (for re-validation, CI).
    fn run_test_file(&self, path: &Path, cwd: &Path) -> Result<TestResult>;
    /// Check if the test command is available in this project.
    fn is_available(&self, cwd: &Path) -> bool;
    /// The test command template from config (e.g., "npx vitest run --reporter=json {file}").
    fn test_command(&self) -> &str;
}
```

### Dependencies (Initial Picks)

| Purpose | Crate | Notes |
|---------|-------|-------|
| SQLite | `rusqlite` | With `bundled` feature |
| Vector search | Brute-force (upgrade to `usearch` if needed) | See Resolved Decisions #2 |
| Tree-sitter | `tree-sitter`, `tree-sitter-typescript`, `tree-sitter-rust` | Native Rust bindings |
| Embeddings | `ort` (ONNX Runtime) | For local MiniLM |
| IDs | `ulid` | Same scheme as prototype |
| CLI | `clap` | With derive macros |
| MCP | Custom minimal stdio JSON-RPC | See Resolved Decisions #1 |
| Serialization | `serde`, `serde_json` | Standard |
| Async | `tokio` | For MCP server |
| Error handling | `thiserror`, `anyhow` | Library vs. application errors |

---

## Implementation Order

### Phase 1: Core Model + Storage
*References: Rust Data Model, SQLite Schema, State Machine Specifications, Error Handling Strategy*

1. Define data model structs (Entity, TypeNode, Relationship, ADR, Chain — see Rust Data Model)
2. Implement SQLite storage with schema from SQLite Schema section
3. Migration runner (see Migration Strategy)
4. Entity CRUD with state machine validation (see Entity State Machine)
5. Relationship CRUD (polymorphic FK handling — see Deletion Rules)
6. Chain/ADR CRUD (circular FK pattern — see Circular FK note)
7. `storage_meta` version counter (see `base_version` Semantics)
8. Tests for all storage operations (see Test Strategy)

### Phase 2: TypeScript Parser
*References: Parser Extraction Specifics, Relationship Semantics (Entity → Type)*

1. Tree-sitter TypeScript integration
2. Entity extraction per boundary table (see TypeScript Entity Boundaries)
3. Signature extraction — parameters, return types, throws (see Data Extracted Per Entity)
4. Data flow extraction — type graph construction (see Data Flow Extraction)
5. Import/export extraction
6. Call extraction (consider AST-based upgrade — see Call Extraction note)
7. Port test cases from prototype (see Test Fixtures)

### Phase 3: Graph Engine + Impact Analysis
*References: MCP Tool Contracts (aivcs_whatIf)*

1. Graph traversal (DFS with configurable depth/direction/relationship types)
2. Entity data flow queries (consumes/produces/throws)
3. whatIf impact analysis (contract change detection, breaking classification, risk scoring)
4. Port and expand prototype's impact analysis logic

### Phase 4: Transaction Pipeline
*References: Transaction Pipeline Details, State Machine Specifications (Chain Phase), Error Handling Strategy*

1. Chain lifecycle (see Chain Phase State Machine — all transitions, guards, side effects)
2. ADR validation (non-empty AC, bugfix requires root_cause)
3. test_proves validation (≥20 chars, unique prefix match, full AC coverage)
4. Commit pipeline (see Commit Pipeline full flow)
5. Rollback + savepoints (see Savepoints)
6. Conflict detection (active chain overlap + version-aware check — see Conflict Detection and `base_version` Semantics)

### Phase 5: Embeddings + Semantic Search
*References: Embedding Text Construction, Resolved Decisions #2 and #4*

1. ONNX Runtime integration for MiniLM-L6-v2 (384-dim)
2. Embedding text construction (see recipe in Parser section)
3. Brute-force cosine similarity over entity_embeddings table
4. Pluggable `EmbeddingBackend` trait

### Phase 6: File Pipeline (Renderer + Snapshots + Materialization)
*References: File Pipeline, Relationship Semantics, Project Initialization (config.toml)*

1. TypeScript renderer (entity → file content)
   - Preamble-aware: shebangs, license headers, file-level directives rendered first
   - Entity ordering: respect `contains` relationship ordinals
   - Orphan comment attachment: leading/trailing comments rendered with their entity
   - Import computation from relationships (consumes + imports edges)
2. Path inference from entity names (dot-path ↔ file path, see Naming Convention)
3. Snapshot subsystem
   - `file_snapshots` table (schema already defined)
   - Render to snapshot (in-memory content + hash), no disk write by default
   - State tracking: missing → snapshot_only → materialized → drifted
4. Materialization (snapshot → disk)
   - Write only when external tools require it: `aivcs test`, `aivcs build`, `aivcs commit`, `aivcs render --materialize`
   - Store `materialized_at` timestamp, verify hash on re-read
5. Drift detection
   - On materialization, store file hash
   - Before commit, compare disk hash to snapshot hash
   - Block commit if drifted files exist (require `aivcs ingest` or `--force`)

### Phase 7: CLI + MCP Server
*References: MCP Tool Contracts, CLI Commands, Resolved Decisions #1*

1. CLI with clap (see CLI Commands spec)
2. MCP server with custom stdio JSON-RPC transport
3. 11 MCP tools (see MCP Tool Contracts for exact schemas):
   - Graph reads: `aivcs_get`, `aivcs_search`, `aivcs_history`
   - Graph writes: `aivcs_patch`, `aivcs_commit`, `aivcs_entity`, `aivcs_abandon`
   - Analysis: `aivcs_whatIf`
   - File pipeline: `aivcs_render`, `aivcs_ingest`
   - Status: `aivcs_status`
4. `aivcs init` command (see Init Sequence)
5. `aivcs status` command — project health, drift detection, exploration chains

### Phase 8: Rust Parser (Second Language)
*References: Parser Extraction Specifics (Language Detection), Primitive Type Seeding*

1. Tree-sitter Rust integration
2. Discover actual trait boundary differences from TS parser
3. Refactor `LanguageParser` trait based on real experience
4. Rust renderer
5. Rust primitive type seeding

### Phase 9: History + Ingest Pipeline
*References: SQLite Schema (entity_snapshots), File Pipeline (Drift Detection)*

1. Append-only entity snapshot log (schema already defined — wire it into commit pipeline)
2. Diff between entity versions
3. Ingest pipeline (disk → graph)
   - Parse file with tree-sitter, match entities to graph by name/kind
   - Create auto-generated ingest chain with provenance metadata
   - Mark ingested entities as low confidence unless `--override` flag
   - Resolve drift: update snapshot hash, reset file state to `materialized`
4. Pre-commit drift check
   - Compare all `materialized` file hashes against disk
   - Block commit if any files are drifted (list them in error message)
   - `aivcs ingest <path>` or `aivcs commit --force` to resolve

### Phase 10: Collaborative Tier (PostgreSQL + pgvector)
*References: Collaborative Feature Tier section*

1. `PostgresStorage` implementation behind existing `Storage` trait
2. pgvector integration (replace brute-force cosine with HNSW index)
3. Branch schema + copy-on-write entity resolution
4. Branch-scoped chains, snapshots, and embeddings
5. Semantic three-way merge (fast-forward, auto-merge, conflict detection)
6. Merge Request schema + auto-checks (impact analysis, AC coverage, type safety)
7. `aivcs_branch` and `aivcs_mr` MCP tools
8. LISTEN/NOTIFY real-time coordination
9. Advisory locks for concurrent entity patching
10. Agent session tracking

---

## SQLite Schema

The prototype used LanceDB (a vector DB) for everything, which was the wrong tool for structured CRUD. The rewrite uses SQLite for all structured data, with a separate vector index for embeddings.

### Design Principles

- **Normalize arrays into child/junction tables** — no JSON arrays for queryable data
- **Foreign keys enforced** (`PRAGMA foreign_keys = ON`)
- **Timestamps as INTEGER** (milliseconds since epoch, matching prototype)
- **CHECK constraints on enums** — catch bad data at the DB level
- **Parameterized queries everywhere** — no string interpolation, ever

### Core Tables

```sql
-- ============================================================
-- ENTITIES — The fundamental unit. Functions, classes, types, etc.
-- ============================================================
CREATE TABLE entities (
    id          TEXT PRIMARY KEY,                -- ULID: "ent_01HXK5..."
    name        TEXT NOT NULL,                    -- Dot-path: "auth.login"
    kind        TEXT NOT NULL CHECK (kind IN (
                    'function', 'class', 'module', 'method', 'type', 'test', 'macro'
                )),
    parent_id   TEXT REFERENCES entities(id) ON DELETE SET NULL,
    source      TEXT,                            -- Implementation code (null if DEFINED only)
    state       TEXT NOT NULL DEFAULT 'DEFINED' CHECK (state IN (
                    'DEFINED', 'SPECIFIED', 'IMPLEMENTED', 'FAILING', 'DEPRECATED'
                )),
    version_ns  TEXT,                            -- "v1", "v2" for versioned entities
    file_path   TEXT,                            -- Explicit path override (null = infer from name)
    leading_comments  TEXT,                      -- Orphan comments before entity (see File Pipeline)
    trailing_comments TEXT,                      -- Orphan comments after entity (last entity in file only)
    created_at  INTEGER NOT NULL,                -- ms since epoch
    modified_at INTEGER NOT NULL,                -- ms since epoch
    UNIQUE(name, version_ns)                     -- Allows "auth.login" v1 and v2 as separate entities.
                                                 -- version_ns is NULL for unversioned (most entities).
                                                 -- SQLite treats each NULL as distinct in UNIQUE, so
                                                 -- multiple unversioned entities with the same name
                                                 -- would NOT conflict — we enforce single-NULL uniqueness
                                                 -- in application code (check before insert).
);

CREATE INDEX idx_entities_kind      ON entities(kind);
CREATE INDEX idx_entities_state     ON entities(state);
CREATE INDEX idx_entities_parent    ON entities(parent_id);
CREATE INDEX idx_entities_file_path ON entities(file_path);

-- ============================================================
-- ENTITY_PREVIOUS_NAMES — Rename history (was JSON array)
-- ============================================================
CREATE TABLE entity_previous_names (
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    renamed_at  INTEGER NOT NULL,                -- When the rename happened
    PRIMARY KEY (entity_id, name, renamed_at)    -- Allows rename cycles: A→B→A records both A entries
);

-- ============================================================
-- TYPE_NODES — First-class type system nodes
-- ============================================================
CREATE TABLE type_nodes (
    id          TEXT PRIMARY KEY,                -- "String", "ts:Credentials", "Promise<User>"
    kind        TEXT NOT NULL CHECK (kind IN (
                    'primitive', 'defined', 'parameterized', 'structural',
                    'external', 'union', 'intersection'
                )),
    language    TEXT,                            -- "typescript", "rust", null for primitives
    defined_by  TEXT REFERENCES entities(id) ON DELETE SET NULL,
    package     TEXT,                            -- For external types
    version     TEXT,                            -- For external types
    created_at  INTEGER NOT NULL
);

CREATE INDEX idx_types_kind       ON type_nodes(kind);
CREATE INDEX idx_types_language   ON type_nodes(language);
CREATE INDEX idx_types_defined_by ON type_nodes(defined_by);

-- ============================================================
-- RELATIONSHIPS — Graph edges between entities and/or types
-- ============================================================
CREATE TABLE relationships (
    from_id     TEXT NOT NULL,                   -- Entity or Type ID
    to_id       TEXT NOT NULL,                   -- Entity or Type ID
    type        TEXT NOT NULL CHECK (type IN (
                    -- Entity → Entity
                    'calls', 'implements', 'tested_by', 'contains', 'imports', 'documents', 'exports',
                    -- Entity → Type
                    'consumes', 'produces', 'throws', 'defines',
                    -- Type → Type
                    'generic_of', 'type_param', 'union_of', 'intersection_of', 'field_of'
                )),
    ordinal     INTEGER NOT NULL DEFAULT 0,      -- Disambiguates multiple edges of same type to same target.
                                                 -- e.g., foo(a: string, b: string) needs two consumes→String
                                                 -- edges with ordinal 0 and 1 (matching param index).
                                                 -- For types that don't need multiplicity, leave as 0.
    metadata    TEXT,                            -- JSON blob for label, index, optional, certainty, source
    PRIMARY KEY (from_id, to_id, type, ordinal)
    -- NOTE: No FK on from_id/to_id. These are polymorphic — they reference
    -- either entities(id) or type_nodes(id). SQLite can't express "references
    -- one of two tables." Referential integrity is enforced in application code.
    -- See Deletion Rules in the Relationship Semantics section.
);

CREATE INDEX idx_rel_from      ON relationships(from_id);
CREATE INDEX idx_rel_to        ON relationships(to_id);
CREATE INDEX idx_rel_from_type ON relationships(from_id, type);
CREATE INDEX idx_rel_to_type   ON relationships(to_id, type);

-- ============================================================
-- CHAINS — Transaction/change tracking
-- ============================================================
CREATE TABLE chains (
    id            TEXT PRIMARY KEY,              -- ULID: "tx_01HXK5..."
    type          TEXT NOT NULL CHECK (type IN ('transaction', 'propagation', 'exploration')),
    name          TEXT NOT NULL,
    phase         TEXT NOT NULL DEFAULT 'DEFINE' CHECK (phase IN (
                      'DEFINE', 'SPECIFY', 'IMPLEMENT', 'COMMITTED', 'ABANDONED', 'BLOCKED'
                  )),
    adr_id        TEXT REFERENCES adrs(id) ON DELETE SET NULL,
    started_at    INTEGER NOT NULL,
    committed_at  INTEGER,                       -- null until committed
    base_version  INTEGER NOT NULL,              -- storage_meta.version at chain creation
    committed_version INTEGER                    -- storage_meta.version assigned at commit (null until committed)
);

CREATE INDEX idx_chains_phase ON chains(phase);
CREATE INDEX idx_chains_type  ON chains(type);

-- ============================================================
-- CHAIN_ENTITIES — Junction: which entities a chain touches
-- ============================================================
CREATE TABLE chain_entities (
    chain_id    TEXT NOT NULL REFERENCES chains(id) ON DELETE CASCADE,
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    PRIMARY KEY (chain_id, entity_id)
);

CREATE INDEX idx_chain_entities_entity ON chain_entities(entity_id);

-- ============================================================
-- CHAIN_TYPES — Junction: which types a chain touches
-- ============================================================
CREATE TABLE chain_types (
    chain_id    TEXT NOT NULL REFERENCES chains(id) ON DELETE CASCADE,
    type_id     TEXT NOT NULL REFERENCES type_nodes(id) ON DELETE CASCADE,
    PRIMARY KEY (chain_id, type_id)
);

-- ============================================================
-- ADRS — Architecture Decision Records (mandatory per change)
-- ============================================================
CREATE TABLE adrs (
    id          TEXT PRIMARY KEY,                -- ULID: "adr_01HXK5..."
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    chain_id    TEXT NOT NULL REFERENCES chains(id) ON DELETE CASCADE,
    type        TEXT NOT NULL CHECK (type IN (
                    'feature', 'bugfix', 'refactor', 'typo', 'test', 'docs'
                )),
    context     TEXT,                            -- Why this change is being made
    root_cause  TEXT,                            -- Required for bugfix type
    created_at  INTEGER NOT NULL
);

CREATE INDEX idx_adrs_entity ON adrs(entity_id);
CREATE INDEX idx_adrs_chain  ON adrs(chain_id);

-- ============================================================
-- ADR_ACCEPTANCE_CRITERIA — Normalized from JSON array
-- ============================================================
CREATE TABLE adr_acceptance_criteria (
    adr_id      TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,                -- Preserves ordering
    criterion   TEXT NOT NULL,
    PRIMARY KEY (adr_id, ordinal)
);

-- ============================================================
-- ADR_ALTERNATIVES — Normalized from JSON array
-- ============================================================
CREATE TABLE adr_alternatives (
    adr_id      TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    option      TEXT NOT NULL,
    rejected    TEXT NOT NULL,                    -- Why it was rejected
    PRIMARY KEY (adr_id, ordinal)
);

-- ============================================================
-- ADR_CONSEQUENCES — Normalized from JSON array
-- ============================================================
CREATE TABLE adr_consequences (
    adr_id      TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    consequence TEXT NOT NULL,
    PRIMARY KEY (adr_id, ordinal)
);

-- ============================================================
-- TEST_PROVES — Which test proves which acceptance criterion
-- Persisted at SPECIFY phase so coverage can be re-validated
-- and aivcs_history can reconstruct why a change was accepted.
-- ============================================================
CREATE TABLE test_proves (
    adr_id              TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    criterion_ordinal   INTEGER NOT NULL,           -- References adr_acceptance_criteria.ordinal
    prove_text          TEXT NOT NULL,               -- The prefix string that matched
    test_entity_id      TEXT REFERENCES entities(id) ON DELETE SET NULL,  -- Test entity (if known)
    PRIMARY KEY (adr_id, criterion_ordinal, prove_text)
);

-- ============================================================
-- ENTITY_EMBEDDINGS — Separate table for vector operations
-- ============================================================
CREATE TABLE entity_embeddings (
    entity_id   TEXT PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
    embedding   BLOB NOT NULL,                   -- 384 x f32 = 1,536 bytes
    updated_at  INTEGER NOT NULL
);

-- ============================================================
-- FILE_SNAPSHOTS — Cached rendered file content (graph-first pipeline)
-- See "File Pipeline: Graph-First, Render-Rarely" for full spec.
-- ============================================================
CREATE TABLE file_snapshots (
    file_path       TEXT PRIMARY KEY,            -- Relative to project root: "src/auth/login.ts"
    content         TEXT NOT NULL,               -- Full rendered file content
    hash            TEXT NOT NULL,               -- SHA-256 of content (for drift detection)
    preamble        TEXT,                        -- File content before first entity (shebangs, licenses, directives)
    state           TEXT NOT NULL DEFAULT 'snapshot_only' CHECK (state IN (
                        'missing', 'snapshot_only', 'materialized', 'drifted'
                    )),
    generated       INTEGER NOT NULL DEFAULT 0,  -- 1 for AI-VCS generated files (don't ingest)
    rendered_at     INTEGER NOT NULL,            -- When snapshot was last rendered from graph
    materialized_at INTEGER                      -- When last written to disk (null if never)
);

CREATE INDEX idx_snapshots_state ON file_snapshots(state);

-- ============================================================
-- ENTITY_SNAPSHOTS — Append-only version history (NEW — prototype had none)
-- ============================================================
CREATE TABLE entity_snapshots (
    id          TEXT PRIMARY KEY,                -- ULID
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    chain_id    TEXT NOT NULL REFERENCES chains(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,                   -- Name at time of snapshot
    kind        TEXT NOT NULL,
    state       TEXT NOT NULL,
    source      TEXT,                            -- Source at time of snapshot
    file_path   TEXT,                            -- file_path at time of snapshot
    version_ns  TEXT,                            -- version_ns at time of snapshot
    snapshot_at INTEGER NOT NULL
    -- NOTE: Snapshots capture entity scalar fields only. Relationships and types
    -- are not snapshotted — they can be reconstructed from the chain's ADR and
    -- the parser output. Full graph-state snapshots are deferred until there's
    -- a concrete use case that requires them.
);

CREATE INDEX idx_snapshots_entity ON entity_snapshots(entity_id);
CREATE INDEX idx_snapshots_chain  ON entity_snapshots(chain_id);
CREATE INDEX idx_snapshots_time   ON entity_snapshots(entity_id, snapshot_at);

-- ============================================================
-- STORAGE_META — Key-value store for global state
-- ============================================================
CREATE TABLE storage_meta (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL
);
-- Seeded: ('version', '0') — monotonic counter, incremented on each committed chain.
-- Used by chains.base_version for conflict detection. See "base_version Semantics."

-- ============================================================
-- SCHEMA_VERSION — Migration tracking
-- ============================================================
CREATE TABLE schema_version (
    version     INTEGER PRIMARY KEY,
    applied_at  INTEGER NOT NULL,
    description TEXT NOT NULL
);
```

### Migration Strategy

Simple version-numbered SQL files. No migration framework — just a `migrations/` directory:

```
migrations/
├── 001_initial_schema.sql
├── 002_add_snapshot_indexes.sql
└── ...
```

On startup:
1. Check `schema_version` table for current version
2. Apply any unapplied migrations in order
3. Each migration runs in a transaction
4. Record version + timestamp after success

### Circular FK: chains ↔ adrs

`chains.adr_id` references `adrs(id)`, and `adrs.chain_id` references `chains(id)`. This is intentional — a chain owns an ADR and an ADR belongs to a chain. The creation order is:

1. Create chain with `adr_id = NULL`
2. Create ADR with `chain_id = chain.id`
3. Update chain: `SET adr_id = adr.id`

SQLite does not check FKs on NULL values, so step 1 succeeds. This three-step pattern must be followed everywhere a chain + ADR pair is created — the `startTransaction` / `addADRToTransaction` functions in the transaction module encapsulate it.

### Notes on Normalization Choices

**Why normalize `acceptance_criteria` instead of storing JSON?**
Because `test_proves` validation needs to query individual criteria. Prefix matching against a JSON array means parsing in application code. With a table, we can do it in SQL if needed, and we get proper ordering guarantees.

**Why do `parent_id`/`defined_by` columns AND `contains`/`defines` relationships both exist?**
These are intentional denormalizations. The **columns are authoritative** — they provide FK referential integrity and fast direct lookups. The **relationships are derived** — they exist so the graph traversal engine can walk containment and definition edges without special-casing columns. The storage layer maintains the invariant: when `parent_id` is set/changed, the corresponding `contains` relationship is created/updated/deleted. Same for `defined_by`/`defines`. There is exactly one writer (the storage CRUD functions), never direct relationship manipulation for these two types.

**Why keep `metadata` as JSON on relationships?**
Because the schema is genuinely variable per relationship type. `consumes` has `label`, `index`, `optional`. `calls` has `certainty`, `source`. Normalizing this into columns would mean a wide, sparse table. JSON is the right call here.

**Why separate `entity_embeddings`?**
Three reasons: (1) embedding updates shouldn't lock entity rows, (2) vector index strategy can change without touching the core schema, (3) most entity queries don't need the embedding blob.

---

## State Machine Specifications

### Entity State Machine

```
                    ┌─────────────────────────────────────┐
                    │                                     ▼
DEFINED ──────► SPECIFIED ──────► IMPLEMENTED ◄────── FAILING
                    ▲                  │                  │
                    │                  │                  │
                    └──────────────────┘                  │
                                       │                  │
                                       ▼                  ▼
                                  DEPRECATED ◄────────────┘
```

| From | To | Guard | Side Effect |
|------|----|-------|-------------|
| DEFINED | SPECIFIED | Tests exist covering all AC | — |
| SPECIFIED | IMPLEMENTED | Implementation passes all tests | Update `source`, `modified_at` |
| IMPLEMENTED | FAILING | Tests fail (detected by runner) | Update `modified_at` |
| FAILING | IMPLEMENTED | Tests pass again | Update `source`, `modified_at` |
| SPECIFIED | DEFINED | Tests removed or AC changed | — |
| IMPLEMENTED | SPECIFIED | Source removed, tests remain | Set `source = NULL`, update `modified_at` |
| Any non-terminal | DEPRECATED | Explicit deprecation | Update `modified_at`, create snapshot |

**Invalid transitions:** DEFINED → IMPLEMENTED (must go through SPECIFIED), DEPRECATED → anything (terminal).

### Chain Phase State Machine

Chains have three types with different lifecycle rules:

**Transaction chains** — the full ceremony path (ADR + tests + validation):
```
DEFINE ──────► SPECIFY ──────► IMPLEMENT ──────► COMMITTED
  │               │                │
  │               │                ├──────► BLOCKED ──► IMPLEMENT
  │               │                │                       │
  ▼               ▼                ▼                       ▼
  └──► ABANDONED ◄┘◄───────────────┘◄──────────────────────┘
```

**Exploration chains** — lightweight working-copy tracking (no ADR, no tests):
```
IMPLEMENT ──────► COMMITTED (only via promotion to transaction)
     │
     └──────────► ABANDONED
```

**Propagation chains** — auto-generated for ingests and cascading fixes:
```
DEFINE ──────► IMPLEMENT ──────► COMMITTED
                   │
                   └──────────► ABANDONED
```

#### Transaction Chain Transitions

| From | To | Guard | Side Effect |
|------|----|-------|-------------|
| DEFINE | SPECIFY | ADR exists with non-empty AC | — |
| DEFINE | ABANDONED | Explicit abort | Rollback all changes |
| SPECIFY | IMPLEMENT | `test_proves` covers all AC | — |
| SPECIFY | DEFINE | AC needs revision | — |
| SPECIFY | ABANDONED | Explicit abort | Rollback all changes |
| IMPLEMENT | COMMITTED | No conflicts, tests pass, validation pipeline passes | Set `committed_at`, create entity snapshots, increment `storage_meta.version` |
| IMPLEMENT | SPECIFY | Implementation rejected | — |
| IMPLEMENT | BLOCKED | Conflict detected with another active chain | — |
| IMPLEMENT | ABANDONED | Explicit abort | Rollback all changes |
| BLOCKED | IMPLEMENT | Conflicts resolved (rebase) | Update `base_version` to current `storage_meta.version` |
| BLOCKED | ABANDONED | Explicit abort | Rollback all changes |
| COMMITTED | — | Terminal | — |
| ABANDONED | — | Terminal | — |

#### Exploration Chain Transitions

| From | To | Guard | Side Effect |
|------|----|-------|-------------|
| IMPLEMENT | COMMITTED | Chain promoted to transaction AND full validation passes | Same as transaction IMPLEMENT → COMMITTED |
| IMPLEMENT | ABANDONED | Explicit abort | Rollback all patches to pre-chain entity states |
| IMPLEMENT | BLOCKED | Conflict detected during promotion | — |

**Promotion:** An exploration chain is promoted to a transaction chain by providing an ADR + acceptance criteria + tests. On promotion:
1. Chain `type` changes from `exploration` to `transaction`
2. ADR is created and linked (same circular FK pattern)
3. `test_proves` is validated against AC
4. Tests are executed
5. If validation passes → COMMITTED
6. If validation fails → chain stays in IMPLEMENT (agent can fix and retry)

**Implicit creation:** `aivcs_patch` and `aivcs_entity` (create/update actions) can auto-create exploration chains. The agent doesn't need to manage chains during exploratory work. The chain is created transparently and reported in the tool response.

**Grouping:** `aivcs_patch` accepts an optional `chain_id`. If provided, the patch is appended to that chain. If omitted, the system either:
- Finds an existing active exploration chain that already touches this entity → appends to it
- Creates a new exploration chain → `"patch: {entity_name}"`

**Pre-patch snapshots:** When an exploration chain first touches an entity, the entity's current state is saved to `TransactionContext.original_entities`. This enables rollback on ABANDONED.

#### Propagation Chain Transitions

| From | To | Guard | Side Effect |
|------|----|-------|-------------|
| DEFINE | IMPLEMENT | Auto-generated ADR exists | — |
| IMPLEMENT | COMMITTED | No conflicts | Set `committed_at`, create entity snapshots |
| IMPLEMENT | ABANDONED | Explicit abort | Rollback all changes |

Propagation chains skip SPECIFY (no test_proves requirement). They carry auto-generated minimal ADRs. Used by `aivcs_ingest` and future cascading-fix operations.

---

## Error Handling Strategy

### Error Taxonomy

Two layers following Rust convention: `thiserror` for library errors (typed), `anyhow` for binary/application errors (contextual).

```rust
/// Core library errors — every storage/domain function returns these.
#[derive(Debug, thiserror::Error)]
pub enum AivcsError {
    // --- Storage ---
    #[error("entity not found: {0}")]
    EntityNotFound(String),

    #[error("type not found: {0}")]
    TypeNotFound(String),

    #[error("chain not found: {0}")]
    ChainNotFound(String),

    #[error("ADR not found: {0}")]
    AdrNotFound(String),

    #[error("duplicate entity name: {0}")]
    DuplicateEntityName(String),

    #[error("duplicate relationship: {from_id} --{rel_type}--> {to_id}")]
    DuplicateRelationship {
        from_id: String,
        to_id: String,
        rel_type: String,
    },

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("migration failed at version {version}: {reason}")]
    MigrationFailed { version: u32, reason: String },

    // --- State Machine ---
    #[error("invalid entity state transition: {from} -> {to}")]
    InvalidEntityTransition { from: String, to: String },

    #[error("invalid chain phase transition: {from} -> {to}")]
    InvalidChainTransition { from: String, to: String },

    // --- Validation ---
    #[error("validation failed: {0}")]
    ValidationFailed(String),

    #[error("ADR validation: {errors:?}")]
    AdrValidation { errors: Vec<String> },

    #[error("test_proves coverage incomplete: {uncovered:?} AC items uncovered")]
    TestProvesCoverage { uncovered: Vec<usize> },

    #[error("bugfix ADR requires root_cause")]
    MissingRootCause,

    // --- Parser ---
    #[error("parse error in {language}: {message}")]
    ParseError { language: String, message: String },

    #[error("no entities found in source")]
    NoEntitiesFound,

    // --- Transaction ---
    #[error("chain conflict: entities {conflicting:?} touched by another active chain")]
    ChainConflict { conflicting: Vec<String> },

    #[error("chain is in terminal state: {0}")]
    ChainTerminal(String),

    #[error("chain phase does not allow this operation: {phase} (expected: {expected})")]
    ChainPhaseInvalid { phase: String, expected: String },

    #[error("chain is not an exploration chain: {0}")]
    NotExplorationChain(String),

    #[error("cannot promote chain: {0}")]
    PromotionFailed(String),

    #[error("rollback failed: {0}")]
    RollbackFailed(String),

    #[error("entity already exists: {0}")]
    EntityAlreadyExists(String),

    #[error("delete requires force flag: {0}")]
    DeleteRequiresForce(String),

    // --- Embedding ---
    #[error("embedding generation failed: {0}")]
    EmbeddingError(String),

    #[error("invalid embedding dimension: expected {expected}, got {got}")]
    EmbeddingDimension { expected: usize, got: usize },

    // --- Test Runner ---
    #[error("test runner not available: {0}")]
    TestRunnerUnavailable(String),

    #[error("tests failed: {passed}/{total} passed, {failures:?}")]
    TestsFailed {
        passed: usize,
        total: usize,
        failures: Vec<String>,
    },

    // --- Config ---
    #[error("project not initialized: {0}")]
    NotInitialized(String),

    #[error("invalid config: {0}")]
    InvalidConfig(String),

    // --- IO ---
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, AivcsError>;
```

### Error Handling Rules

1. **Storage layer** returns `AivcsError` — never panics, never unwraps
2. **MCP/CLI binaries** convert `AivcsError` to user-facing messages via `anyhow` context
3. **Validation pipeline** is fail-fast *between* stages (ADR → Syntax → Coverage → Type → Test → Coherence — stop at first failing stage) but collects *within* a stage (e.g., ADR validation returns all invalid fields, not just the first)
4. **Transaction rollback errors** are logged but don't mask the original error — the original failure is what the user needs to see

---

## MCP Tool Contracts

11 tools organized by the graph-first pipeline. Each takes JSON input via MCP protocol, returns JSON output. Error responses use `isError: true`.

**Tool categories:**
- **Graph reads:** `aivcs_get`, `aivcs_search`, `aivcs_history`
- **Graph writes:** `aivcs_patch`, `aivcs_commit`, `aivcs_entity`, `aivcs_abandon`
- **Analysis:** `aivcs_whatIf`
- **File pipeline:** `aivcs_render`, `aivcs_ingest`
- **Status:** `aivcs_status`

### Tool 1: `aivcs_get`

**Purpose:** Retrieve a single entity with optional context enrichment.

```
Input:
  name: string          — Entity name (e.g., "auth.login")       } one required
  id: string            — Entity ID (e.g., "ent_01HXK5...")      }
  include: string[]     — What to enrich with. Default: ["all"]
                          Values: "source", "adr", "relationships", "all"

Output (success):
  id: string
  name: string
  kind: EntityKind
  state: EntityState
  created_at: i64
  modified_at: i64
  source?: string                           — if include has "source" or "all"
  adr?: {                                   — if include has "adr" or "all"
    id, type, acceptance_criteria, context
  }
  relationships?: {                         — if include has "relationships" or "all"
    outgoing: [{ type: string, to_id: string, to_name: string?, ordinal: i32, metadata: object? }]
    incoming: [{ type: string, from_id: string, from_name: string?, ordinal: i32, metadata: object? }]
  }
  // to_name/from_name are resolved entity names (null if target is a type node, not an entity)

Errors:
  — Neither name nor id provided
  — Entity not found
```

### Tool 2: `aivcs_search`

**Purpose:** Semantic or text search for entities.

```
Input:
  query: string          — REQUIRED. Natural language query
  kind?: EntityKind      — Filter by entity kind
  state?: EntityState    — Filter by state
  limit?: u32            — Default: 10

Output:
  query: string
  matchType: "semantic" | "text"
  count: u32
  results: [{
    name, kind, state, id,
    score: f32            — similarity score (semantic only)
  }]

Behavior:
  1. Try semantic search (generate embedding, cosine similarity)
  2. Discard results with similarity score < 0.3 (below this, matches are noise)
  3. If zero results remain or embedding generation failed: fall back to case-insensitive
     text substring match against entity names
  4. Filters (kind, state) apply to both paths
  5. Results sorted by score descending (semantic) or alphabetical (text)
```

### Tool 3: `aivcs_whatIf`

**Purpose:** Impact analysis. "What breaks if I change this entity?"

```
Input:
  entity: string         — REQUIRED. Entity name or ID
  proposedSource: string — REQUIRED. The proposed new source code
  includeTransitive?: bool — Default: true
  depth?: u32            — Default: 3, max: 10

Output:
  summary: string                           — Human-readable one-liner
  contractChanges: [{
    type: "consumes_added" | "consumes_removed" | "consumes_modified"
          | "produces_changed" | "throws_added" | "throws_removed",
    breaking: bool,
    details: string
  }]
  affectedEntities: [{
    id, name, depth, reason, changeRequired, autoFixable, suggestedFix?
  }]
  testImplications: [{
    id, name, stillValid: bool, reason
  }]
  breakingChanges: [{ severity, description, affectedCount }]
  suggestions: string[]
  metrics: {
    affectedCount, breakingCount, testCount, testsInvalid,
    riskScore: f32,                         — 0.0-1.0
    risk: "high" | "medium" | "low"         — >0.7 / >0.4 / else
  }
```

### Tool 4: `aivcs_patch`

**Purpose:** Update an entity's source in the graph. This is the **primary edit operation** for AI agents. Every patch is tracked in a chain (exploration chain by default). No file I/O occurs — the graph is updated and any cached snapshot for the entity's file is invalidated.

```
Input:
  entity: string         — REQUIRED. Entity name or ID
  source: string         — REQUIRED. New source code for the entity
  kind?: EntityKind      — Override kind (auto-detected from source if omitted)
  chain_id?: string      — Append to this chain. If omitted: reuses active exploration
                           chain for this entity, or creates a new one.
  revert?: bool          — If true, ignore `source` and restore entity to pre-chain
                           state (rollback this entity's patches in the active chain).
                           Default: false

Output:
  entity: { name, id, kind, state }
  chain: { id, name, type, phase }          — The chain tracking this patch
  snapshotInvalidated: string?              — File path whose snapshot was invalidated (if any)
  dataFlow: {
    types: u32,                             — Number of types extracted from new source
    relationships: u32                      — Number of relationships extracted
  }

Behavior:
  1. Resolve entity by name or ID
  2. Resolve or create chain:
     a. If chain_id provided → use it (must be active exploration or transaction in IMPLEMENT)
     b. Else find active exploration chain touching this entity → use it
     c. Else create new exploration chain (name: "patch: {entity_name}")
  3. If this is the first patch to this entity in this chain:
     save entity's current state to TransactionContext.original_entities
  4. If revert: restore entity from TransactionContext, remove from chain_entities, return
  5. Parse new source to extract signature, types, relationships
  6. Update entity source in graph
  7. Replace outgoing consumes/produces/throws/defines relationships with new ones
  8. Regenerate embedding
  9. Invalidate file snapshot (set state → missing)
  10. Add entity to chain_entities (if not already)
  11. Return updated entity + chain + extraction summary

Errors:
  — Entity not found
  — Parse error in source
  — No entities found in source
  — chain_id references a terminal chain (COMMITTED or ABANDONED)
  — chain_id references a chain in DEFINE or SPECIFY phase (patches need IMPLEMENT)
```

### Tool 5: `aivcs_commit`

**Purpose:** Run the full commit pipeline. Two modes: (1) fresh commit — creates a new transaction chain from scratch, or (2) promote — promotes an existing exploration chain to a transaction chain and commits it. Materializes files to disk for test execution.

```
Input:
  entityName: string        — REQUIRED (unless chain_id provided with promote: true)
  acceptance_criteria: [string] — REQUIRED, non-empty
  type?: ADRType            — Default: "feature"
  context?: string
  root_cause?: string       — REQUIRED if type == "bugfix"
  testSource?: string
  testProves?: [string]     — Must prefix-match AC items
  implementationSource?: string — If omitted and entity already has source (e.g., from prior
                                  aivcs_patch calls), uses the current source in the graph
  kind?: EntityKind         — Auto-detected if omitted
  skipTests?: bool          — Default: false
  chain_id?: string         — If provided: promote this exploration chain to transaction.
                              The chain's entities become the commit scope.

Output (success):
  success: true
  entity: { name, id, kind, state }         — Primary entity (or first entity if promoting multi-entity chain)
  chain: { id, phase, promoted: bool }
  entities: [{ name, id, kind, state }]     — All entities in the chain (for promoted chains)
  warnings: [string]

Output (failure):
  success: false
  errors: [string]
  validationErrors: object
  warnings: [string]

Behavior:
  Fresh commit (no chain_id):
  — Creates new transaction chain, runs full DEFINE → SPECIFY → IMPLEMENT → COMMITTED pipeline
  — If implementationSource is omitted but entity already has source, uses existing source

  Promote (chain_id provided):
  — Validates chain is an exploration chain in IMPLEMENT phase
  — Changes chain type: exploration → transaction
  — Creates ADR linked to chain with provided acceptance_criteria
  — Validates test_proves against AC
  — Runs tests (materializes files to disk)
  — If validation passes → COMMITTED
  — If validation fails → chain stays in IMPLEMENT as a transaction chain (agent can fix and retry)

  Both modes:
  — Blocks if any file in the entity's dependency graph is drifted
  — Materializes files to disk before test execution
  — Invalidated snapshots are re-rendered before materialization
```

### Tool 6: `aivcs_history`

**Purpose:** Get change history. Two modes: (1) entity history — changes to a specific entity, or (2) project log — recent activity across all entities.

```
Input:
  entity?: string         — Entity name or ID. If omitted: project-wide log mode.
  limit?: u32             — Default: 20
  include?: string[]      — Default: ["all"]. Values: "adrs", "chains", "names", "diff", "all"
  since?: i64             — Only events after this timestamp (ms since epoch)

Output (entity mode — entity provided):
  entity: { name, id, kind, state, created_at, modified_at }
  previousNames?: [string]
  adrs?: [{ id, type, acceptance_criteria, context, created_at }]
  chains?: [{ id, name, type, phase, started_at, committed_at }]
  diff?: {                                  — If include has "diff": compare current state vs last committed snapshot
    hasUncommitted: bool,                   — Entity is in an active exploration chain
    chain?: { id, name }                    — The exploration chain (if any)
    source: {
      before: string?,                      — Source at last committed snapshot (null if never committed)
      after: string                         — Current source in graph
    }
  }
  timeline: [{                              — Always present, capped by `limit` param
    type: "created" | "adr" | "chain_start" | "chain_commit" | "rename" | "patch",
    timestamp: i64,
    description: string,
    chain_id?: string                       — Chain associated with this event
  }]                                        — Sorted by timestamp DESC, limited to `limit` entries

Output (project log mode — no entity):
  version: i64                              — Current storage_meta version
  log: [{                                   — Recent committed chains across all entities
    chain: { id, name, type, phase, committed_at },
    entities: [string],                     — Entity names touched by this chain
    adr?: { type, context }                 — Summary of the chain's ADR
  }]                                        — Sorted by committed_at DESC, limited to `limit` entries

Notes:
  — Project log mode is the equivalent of `git log` — it shows recent committed work.
  — Entity diff mode compares current graph state to the latest entity_snapshot.
    If the entity has uncommitted patches (in an exploration chain), the diff shows
    what would change if the chain were committed.
  — "patch" timeline events are recorded when aivcs_patch modifies an entity within
    an exploration chain, providing a complete audit trail from first patch to commit.
```

### Tool 7: `aivcs_render`

**Purpose:** Render a file from the graph. Returns snapshot content. Optionally materializes to disk.

This replaces the old `aivcs_get_file`. The key difference: rendering is explicit and lazy. AI agents typically don't need files — they work with entities. Rendering happens when external tools need files or when the agent explicitly requests it.

```
Input:
  path?: string           — File path (e.g., "src/auth/login.ts")   } one required
  entity?: string         — Entity name to infer path from          }
  materialize?: bool      — Write to disk. Default: false

Output:
  path: string
  entities: [string]      — Entity IDs that contribute to this file
  content: string         — Rendered file content
  hash: string            — SHA-256 of content
  state: FileState        — "snapshot_only" or "materialized"
  materialized: bool      — Whether file was written to disk

Behavior:
  1. If cached snapshot exists and is valid: return it
  2. Otherwise: render from graph (preamble → imports → entities)
  3. Cache as snapshot with hash
  4. If materialize: write to disk, update state to "materialized"
```

### Tool 8: `aivcs_ingest`

**Purpose:** Parse files from disk into the graph. This is the **only way** external file changes enter the graph. Supports single file or recursive directory import. Replaces the old `aivcs_set_file`.

**ADR Enforcement:** Creates auto-generated propagation chains (type: `propagation`, name: `"ingest: {path}"`) with minimal ADRs per entity (type: `docs`, acceptance_criteria: `["Ingest entity from {path}"]`). Entities created via ingest start in `DEFINED` state.

```
Input:
  path: string            — REQUIRED. File path or directory to ingest
  content?: string        — File content (if omitted, reads from disk. Ignored for recursive.)
  createMissing?: bool    — Default: true
  recursive?: bool        — If true and path is a directory: walk all files matching
                            configured language extensions. Default: false

Output (single file):
  path: string
  moduleName: string
  chain: { id, phase }    — The auto-created propagation chain
  preamble?: string       — Extracted file preamble (if any)
  entities: {
    total: u32,
    created: [string],    — Entity names created
    updated: [string],    — Entity names updated
    skipped: [string]     — Entity names not found (if createMissing: false)
  }
  types: u32              — Number of types extracted
  relationships: u32      — Number of relationships extracted

Output (recursive):
  directory: string
  files: u32              — Total files processed
  skippedFiles: u32       — Files with unrecognized extensions (skipped)
  chain: { id, phase }    — Single propagation chain for entire import
  entities: {
    total: u32,
    created: u32,
    updated: u32,
    skipped: u32
  }
  types: u32
  relationships: u32
  errors: [{ path: string, error: string }]  — Files that failed to parse (non-fatal)

Behavior (single file):
  1. Parse file content with language-appropriate parser (dispatch by extension)
  2. Extract preamble (everything before first entity)
  3. Extract entities, types, relationships, orphan comments
  4. Attach orphan comments to nearest entities (following preferred)
  5. Create propagation chain + ADR per entity
  6. Upsert entities, types, relationships into graph
  7. Cache snapshot with hash, clear drift state

Behavior (recursive):
  1. Walk directory, collect files matching configured extensions (from config.toml)
  2. Create single propagation chain for entire import (name: "ingest: {directory}")
  3. Process each file in dependency-aware order:
     a. Files with no imports first, then files that import previously processed files
     b. If circular dependencies: process in filesystem order (best effort)
  4. For each file: same steps as single-file mode, sharing the same chain
  5. Cross-file relationships (imports, calls) resolved after all files processed
  6. Report per-file errors without aborting (partial import is better than no import)
```

### Tool 9: `aivcs_status`

**Purpose:** Show project status — active chains (including uncommitted exploration work), file states, drift.

```
Input:
  (no required parameters)
  includeFiles?: bool     — Include file state summary. Default: true
  includeChains?: bool    — Include active chains. Default: true

Output:
  version: i64            — Current storage_meta version
  files: {
    total: u32,
    snapshot_only: u32,
    materialized: u32,
    drifted: u32,
    driftedPaths: [string]  — Paths of drifted files (for resolution)
  }
  chains: {
    active: u32,
    blocked: u32,
    exploration: u32,                       — Uncommitted exploration chains (working copy)
    activeChains: [{
      id, name, type, phase,
      entities_touched: u32,
      entities: [string]                    — Entity names touched by this chain
    }]
  }
  entities: {
    total: u32,
    dirty: u32,                             — Entities touched by active exploration chains
    byState: { DEFINED: u32, SPECIFIED: u32, IMPLEMENTED: u32, FAILING: u32, DEPRECATED: u32 }
  }

Notes:
  — "dirty" entities are those in active exploration chains (uncommitted working copy).
    This is the equivalent of `git status` showing modified files.
  — Exploration chains appear in activeChains with type: "exploration".
  — An agent should review dirty entities before starting new work or committing.
```

### Tool 10: `aivcs_entity`

**Purpose:** CRUD operations on entities. Create, read (alias for `aivcs_get`), update, rename, deprecate, or delete entities. Creates exploration chains for mutations. This is the lightweight counterpart to `aivcs_commit` — use it for scaffolding, exploration, and entity management that doesn't need the full ADR/test ceremony.

```
Input:
  action: string           — REQUIRED. One of: "create", "update", "rename", "deprecate", "delete"
  entity?: string          — Entity name or ID. Required for all actions except "create"
  name?: string            — For "create": entity name. For "rename": new name.
  kind?: EntityKind        — For "create": entity kind. For "update": new kind.
  source?: string          — For "create"/"update": entity source code
  file_path?: string       — For "create"/"update": explicit file path override
  parent?: string          — For "create"/"update": parent entity name or ID
  chain_id?: string        — Append to this chain. If omitted: auto-manages exploration chains.
  force?: bool             — For "delete": required (hard delete destroys history).
                             Default: false

Output:
  action: string
  entity: { name, id, kind, state, file_path? }
  chain: { id, name, type, phase }          — The chain tracking this mutation
  previousName?: string                     — For "rename": the old name

Behavior:

  "create":
  1. Validate name is unique (respecting version_ns)
  2. Create entity in DEFINED state (source optional — null if scaffolding)
  3. If source provided: parse, extract data flow, generate embedding
  4. If parent provided: set parent_id, create `contains` relationship
  5. Track in exploration chain (create or append)

  "update":
  1. Resolve entity
  2. Apply field updates (kind, source, file_path, parent)
  3. If source changed: re-extract data flow, regenerate embedding, invalidate snapshot
  4. Track in exploration chain

  "rename":
  1. Resolve entity
  2. Record old name in entity_previous_names with timestamp
  3. Update entity name
  4. Invalidate file snapshots for both old and new inferred paths
  5. Track in exploration chain
  Side effects:
  — Callers' file snapshots are NOT auto-invalidated (agent should use aivcs_whatIf
    to discover affected entities and patch them)

  "deprecate":
  1. Resolve entity
  2. Transition state → DEPRECATED (creates entity snapshot)
  3. Track in exploration chain
  Entity and all history preserved. This is the preferred way to remove code.

  "delete":
  1. Requires force: true (safety check — hard delete destroys snapshot history)
  2. Resolve entity
  3. Delete relationships, ADRs, chain_entities, snapshots, embeddings (see Deletion Rules)
  4. Delete entity
  5. Track in exploration chain
  Use only for erroneously created entities. Prefer "deprecate" for production code.

Errors:
  — Entity not found (for update/rename/deprecate/delete)
  — Duplicate entity name (for create/rename)
  — Invalid state transition (for deprecate — already DEPRECATED)
  — Delete without force: true
  — Terminal chain_id
```

### Tool 11: `aivcs_abandon`

**Purpose:** Abandon an exploration chain, rolling back all patches to pre-chain entity states. Equivalent to `git checkout -- .` for discarding uncommitted work.

```
Input:
  chain_id: string         — REQUIRED. The exploration chain to abandon.

Output:
  chain: { id, name, phase: "ABANDONED" }
  rolledBack: [{
    entity: string,        — Entity name
    restoredFrom: string   — "pre-chain state restored"
  }]

Behavior:
  1. Validate chain is an exploration chain in IMPLEMENT phase
  2. For each entity in chain_entities:
     a. Restore entity from TransactionContext.original_entities
     b. Re-extract relationships from restored source
     c. Regenerate embedding
     d. Invalidate file snapshot
  3. Transition chain → ABANDONED
  4. Return list of rolled-back entities

Errors:
  — Chain not found
  — Chain is not an exploration chain
  — Chain is in terminal state (already COMMITTED or ABANDONED)
```

---

## CLI Commands

The CLI (`aivcs-cli`) wraps the same core library as the MCP server. Output defaults to human-readable; `--json` flag on any command switches to JSON (matching MCP output schemas).

```
# --- Setup ---

aivcs init [--name <name>]
    Initialize .aivcs/ in current directory. Creates config.toml, SQLite DB,
    runs migrations, seeds primitive types.

# --- Graph reads ---

aivcs get <name-or-id> [--include source,adr,relationships]
    Get entity details. Mirrors aivcs_get MCP tool.

aivcs search <query> [--kind <kind>] [--state <state>] [--limit <n>]
    Semantic/text search. Mirrors aivcs_search MCP tool.

aivcs history [<name-or-id>] [--limit <n>] [--include adrs,chains,names,diff]
    [--since <timestamp>]
    Entity change history (if name provided) or project-wide log (if omitted).
    --include diff shows current vs last committed source.
    Mirrors aivcs_history MCP tool.

aivcs list [entities|types|chains|adrs] [--kind <kind>] [--state <state>]
    [--chain-type <type>] [--limit <n>]
    List resources with optional filters.
    --chain-type filters chains by type (transaction, exploration, propagation).

# --- Graph writes ---

aivcs entity create <name> --kind <kind> [--source <file>] [--parent <name>]
    [--file-path <path>] [--chain <chain-id>]
    Create a new entity. Tracked in exploration chain.

aivcs entity update <name-or-id> [--source <file>] [--kind <kind>]
    [--parent <name>] [--file-path <path>] [--chain <chain-id>]
    Update entity fields. Tracked in exploration chain.

aivcs entity rename <name-or-id> --to <new-name> [--chain <chain-id>]
    Rename an entity. Records old name in history. Tracked in exploration chain.

aivcs entity deprecate <name-or-id> [--chain <chain-id>]
    Transition entity to DEPRECATED state. Preserves all history.

aivcs entity delete <name-or-id> --force
    Hard delete an entity and all associated data. Use only for cleanup.

aivcs patch <name-or-id> --source <file> [--chain <chain-id>] [--revert]
    Update entity source in graph. Tracked in exploration chain.
    --revert restores entity to pre-chain state (discard patches).
    Mirrors aivcs_patch MCP tool.

aivcs commit <entity-name> --ac <criterion>... [--type <adr-type>]
    [--context <text>] [--root-cause <text>]
    [--test-source <file>] [--test-proves <prove>...]
    [--source <file>] [--kind <kind>] [--skip-tests]
    [--chain <chain-id>]
    Run commit pipeline. --chain promotes an exploration chain.
    If --source is omitted and entity already has source, uses existing.
    Materializes files to disk for test execution.
    Mirrors aivcs_commit MCP tool.

aivcs abandon <chain-id>
    Abandon an exploration chain. Rolls back all patches to pre-chain state.
    Mirrors aivcs_abandon MCP tool.

# --- Analysis ---

aivcs whatif <name-or-id> --source <file> [--depth <n>] [--no-transitive]
    Impact analysis. Reads proposed source from file.
    Mirrors aivcs_whatIf MCP tool.

# --- File pipeline ---

aivcs render <path-or-entity> [--materialize] [--all]
    Render file(s) from graph. Returns snapshot content by default.
    --materialize writes to disk. --all renders all known files.
    Mirrors aivcs_render MCP tool.

aivcs ingest <path> [--content <file>] [--no-create] [--recursive]
    Parse file(s) from disk into graph. Creates propagation chain + ADR.
    --recursive walks directory, processes all files with configured extensions.
    The only way external file changes enter the graph.
    Mirrors aivcs_ingest MCP tool.

# --- Status ---

aivcs status
    Show project status: active chains (including exploration), file states,
    drift, dirty entities, entity counts.
    Mirrors aivcs_status MCP tool.

aivcs drift
    Show drifted files and resolution options. Shorthand for
    aivcs status with focus on drifted files.
```

All commands accept `--json` to output the same schema as the corresponding MCP tool.

---

## Relationship Semantics

### Entity → Entity Relationships

| Type | Meaning | Cardinality | Created When | Cascade on Delete |
|------|---------|-------------|--------------|-------------------|
| `calls` | A invokes B | many-to-many | Parser finds function call | Remove edge |
| `implements` | Class A implements interface B | many-to-many | Parser finds `implements` clause | Remove edge |
| `tested_by` | A is tested by test entity B | many-to-many | `aivcs_commit` with test entity | Remove edge |
| `contains` | Module/class A contains B | one-to-many | Parser finds nested declaration | Remove edge (child keeps `parent_id` set to NULL) |
| `imports` | A imports B | many-to-many | Parser finds import statement | Remove edge |
| `documents` | Doc entity A documents B | many-to-many | Explicit creation | Remove edge |
| `exports` | Module A exports entity B | many-to-many | Parser finds export statement | Remove edge |

### Entity → Type Relationships

| Type | Meaning | Cardinality | Metadata | Ordinal | Created When |
|------|---------|-------------|----------|---------|--------------|
| `consumes` | Function A takes type B as parameter | many-to-many | `label` (param name), `index` (position), `optional` (bool) | **param index** — required, enables `foo(a: string, b: string)` | Data flow extraction from signature |
| `produces` | Function A returns type B | many-to-one | — | 0 | Data flow extraction from return type |
| `throws` | Function A can throw type B | many-to-many | — | 0 (or index if ordered) | Data flow extraction from throw statements |
| `defines` | Entity A defines type B | one-to-one | — | 0 | Parser finds type/interface/class declaration |

### Type → Type Relationships

| Type | Meaning | Example | Ordinal | Created When |
|------|---------|---------|---------|--------------|
| `generic_of` | Parameterized → base | `Promise<User>` → `Promise` | 0 | Type decomposition |
| `type_param` | Parameterized → param | `Promise<User>` → `User` (index: 0) | **type param index** — enables `Map<string, string>` | Type decomposition |
| `union_of` | Union → member | `A \| B` → `A`, `A \| B` → `B` | member index | Type decomposition |
| `intersection_of` | Intersection → member | `A & B` → `A` | member index | Type decomposition |
| `field_of` | Structural → field type | `{ foo: string }` → `string` (label: "foo") | **field index** — enables `{ a: string, b: string }` | Type decomposition |

### Deletion Rules

Relationships have polymorphic `from_id`/`to_id` (can reference entities or types), so they have **no FK constraints**. Relationship cleanup is **application-level code**, not DB CASCADE. Everything else uses DB-level CASCADE/SET NULL.

When an **entity** is deleted:
1. All relationships where entity is `from_id` or `to_id` — **deleted (app-level)**
2. All ADRs for entity — **deleted (CASCADE)**
3. All chain_entities references — **deleted (CASCADE)**
4. All snapshots — **deleted (CASCADE)**
5. All embeddings — **deleted (CASCADE)**
6. `parent_id` references from children — **set NULL (FK)**
7. `defined_by` references from types — **set NULL (FK)**

**Note on entity deletion vs. deprecation:** Hard-deleting an entity destroys its snapshot history. The preferred workflow is to transition to `DEPRECATED` state, which preserves the entity and all its history. Hard delete (`DELETE FROM entities`) is for cleanup of erroneously created entities, not for removing production code. The CLI and MCP tools should default to deprecation; hard delete requires a `--force` flag or explicit confirmation.

When a **type** is deleted:
1. All relationships where type is `from_id` or `to_id` — **deleted (app-level)**
2. All chain_types references — **deleted (CASCADE)**

When a **chain** is deleted:
1. All ADRs for chain — **deleted (CASCADE)**
2. All chain_entities/chain_types — **deleted (CASCADE)**
3. All snapshots for chain — **deleted (CASCADE)**

The entity/type deletion functions in the storage layer **must** delete relationships before deleting the entity/type itself. Wrap both in a single SQLite transaction.

---

## Test Strategy

### Test Categories

| Category | What It Tests | Location | Runs When |
|----------|--------------|----------|-----------|
| **Unit** | Individual functions, state machines, validation logic | `tests/unit/` | Every build |
| **Integration** | Storage ↔ SQLite, parser ↔ tree-sitter | `tests/integration/` | Every build |
| **MCP contract** | Tool input/output schemas match spec | `tests/mcp/` | Every build |
| **Roundtrip** | Parse → store → retrieve → render produces valid output | `tests/roundtrip/` | CI |
| **Snapshot** | Parser output for known source files doesn't regress | `tests/snapshots/` | CI |

### Coverage Expectations

- **Storage CRUD**: Every table has create/read/update/delete tests. Parameterized queries tested with edge cases (quotes, unicode, empty strings).
- **State machines**: Every valid transition tested. Every invalid transition tested (assert error).
- **Validation**: Happy path + every error variant. `test_proves` coverage logic tested exhaustively.
- **Parser**: Known TypeScript fixtures with expected entity/relationship output. At minimum: functions, async functions, classes with methods, interfaces, type aliases, imports, exports, arrow functions, nested declarations.
- **Impact analysis**: Known graph → known proposed change → assert affected entities, breaking classification, suggestions.
- **Transaction pipeline**: Full commit flow, rollback flow, conflict detection, savepoint/partial rollback.

### Test Fixtures

```
tests/
├── fixtures/
│   ├── typescript/
│   │   ├── simple_function.ts      — Basic function extraction
│   │   ├── class_with_methods.ts   — Class + method hierarchy
│   │   ├── complex_types.ts        — Generics, unions, intersections
│   │   ├── imports_exports.ts      — Import/export patterns
│   │   ├── async_throws.ts         — Async functions with throw statements
│   │   └── nested_modules.ts       — Module hierarchy
│   └── rust/                       — Added in Phase 8
│       └── ...
├── unit/
├── integration/
├── mcp/
├── roundtrip/
└── snapshots/
```

### Testing Rules

1. **No test touches the filesystem** unless it's a renderer/file-watcher test (and those use `tempdir`)
2. **Every storage test gets a fresh in-memory SQLite** (`:memory:` or temp file)
3. **Parser snapshot tests** use `insta` crate for snapshot management
4. **MCP tests** validate JSON schema conformance, not just happy-path

---

## Project Initialization & On-Disk Layout

### `aivcs init`

Creates a `.aivcs/` directory in the project root:

```
my-project/
├── .aivcs/
│   ├── config.toml          — Project configuration
│   ├── aivcs.db             — SQLite database (all structured data + embeddings)
│   └── migrations/           — Applied migration log (optional, for debugging)
├── src/
│   └── ...                   — Actual source code
└── ...
```

Embeddings are stored in the `entity_embeddings` table as BLOBs and loaded into memory for brute-force cosine similarity (see Resolved Decisions #2). If a dedicated vector index is added later (e.g., `usearch`), its index file would live here as `embeddings.idx`.

### `config.toml`

```toml
[project]
name = "my-project"
version = "0.1.0"

[languages.typescript]
source_root = "src"
file_extensions = [".ts", ".tsx"]               # Multiple extensions supported
test_command = "npx vitest run --reporter=json {file}"

[languages.rust]
source_root = "src"
file_extensions = [".rs"]
test_command = "cargo test --message-format=json"

[embedding]
backend = "onnx"                    # "onnx" | "api"
model = "all-MiniLM-L6-v2"
dimension = 384

[storage]
db_path = ".aivcs/aivcs.db"        # Relative to project root
```

### Init Sequence

1. Create `.aivcs/` directory
2. Write default `config.toml`
3. Create SQLite database
4. Run all migrations
5. Seed `storage_meta` with `('version', '0')`
6. Seed primitive types for each configured language

### Primitive Type Seeding

Primitive types are **per-language**. Each `LanguageParser` impl provides a `primitive_types()` method returning type nodes to seed. Seeding happens at init and when a new language is added to config.

| Language | Primitives (TypeNode entries) |
|----------|------------------------------|
| TypeScript | `string`, `number`, `boolean`, `null`, `undefined`, `void`, `never`, `any`, `unknown`, `symbol`, `bigint` — all with `kind: primitive`, `language: "typescript"`. Lowercase matches TS source syntax. The prototype used capitalized names (String, Number) which was called out as a flaw — the rewrite normalizes to lowercase. |
| Rust | `i8`..`i128`, `u8`..`u128`, `f32`, `f64`, `bool`, `char`, `str`, `String`, `()` — with `kind: primitive`, `language: "rust"` |

Cross-language primitives (e.g., `String` in both TS and Rust) share a single TypeNode if the ID matches, or get language-prefixed IDs (`rust:String`) if semantics differ. The exact deduplication strategy will emerge when the Rust parser is built (Phase 8) — don't over-design this now.

---

## Parser Extraction Specifics

### Language Detection and Parser Dispatch

When `aivcs_ingest` receives a file path, the parser is selected by file extension, matched against the `[languages.*]` sections in `config.toml`:

| Extension | Language Key | Parser |
|-----------|-------------|--------|
| `.ts`, `.tsx` | `typescript` | `TypeScriptParser` |
| `.rs` | `rust` | `RustParser` (Phase 8) |

Extensions are mapped from the `file_extensions` array in each `[languages.*]` config section. Multiple extensions per language are supported (e.g., `.ts` and `.tsx` both map to `typescript`). If no matching language is configured, return `AivcsError::ParseError` with a message naming the unrecognized extension. The parser registry is a `HashMap<String, Box<dyn LanguageParser>>` keyed by extension, built at init from config.

The renderer uses the same dispatch: entity → inferred file path → extension → language → renderer.

### What Constitutes an Entity Boundary

The parser uses tree-sitter AST node types to identify entities. Each language defines its own mapping.

#### TypeScript Entity Boundaries

| AST Node Type | Entity Kind | Boundary Rule |
|---------------|-------------|---------------|
| `function_declaration` | function | Entire node including body |
| `arrow_function` (in `variable_declarator`) | function | From variable name to end of arrow body |
| `function_expression` (in `variable_declarator`) | function | From variable name to end of function body |
| `class_declaration` | class | Entire node; methods extracted as children |
| `method_definition` (inside class) | method | Entire node; parent = containing class |
| `interface_declaration` | type | Entire node |
| `type_alias_declaration` | type | Entire node |
| `export_statement` wrapping any of above | (same) | Unwrap export, extract inner node |

**Naming Convention:**
- Top-level entities: `{moduleName}.{entityName}` where moduleName is inferred from file path
- Methods: `{moduleName}.{className}.{methodName}`
- Module name inference: `src/auth/login.ts` → module name `auth.login`

**Module Entity Creation:**
Module entities (kind: `module`) are **implicitly created** by the parser when processing a file, not from explicit `module` declarations in source:
- Each file gets a module entity named after its inferred module path (e.g., `auth.login` for `src/auth/login.ts`)
- Created during `aivcs_ingest` or `aivcs_commit` if it doesn't already exist
- All top-level entities in the file get `parent_id` set to the module entity (and a corresponding `contains` relationship)
- `index.ts` files create module entities for the directory (e.g., `src/auth/index.ts` → module `auth`)
- Module entities have `source: null` and `state: DEFINED`
- Nested modules (directories containing modules) get their own module entities with `parent_id` pointing to the parent module

### Data Extracted Per Entity

**For functions and methods:**
```
name: string                    — Qualified dot-path name
kind: function | method
source: string                  — Full source text from start to end position
signature:
  parameters: [{
    name: string               — Parameter name
    type: string               — Type annotation (or "any" if missing)
    optional: bool             — Has ? suffix or default value
    index: u32                 — Position in parameter list
  }]
  returnType: string | null    — Return type annotation
  isAsync: bool                — async keyword present
  throws: [string]             — Types from throw statements in body
```

**For classes:**
```
name: string
kind: class
source: string
children: [ParsedEntity]       — Methods extracted recursively
typeDefinition:
  name: string
  kind: "class"
  source: string
```

**For types (interface/type alias):**
```
name: string
kind: type
source: string
typeDefinition:
  name: string
  kind: "interface" | "type"
  source: string
```

### Embedding Text Construction

When generating an embedding for an entity, the input text is constructed from multiple fields to capture semantic meaning:

```
"{kind}: {name}\n{acceptance_criteria_joined}\n{source_truncated}"
```

- `kind`: Entity kind as string (e.g., "function")
- `name`: Full dot-path name (e.g., "auth.login")
- `acceptance_criteria_joined`: All AC items joined with `\n`, or empty string if none
- `source_truncated`: First 200 characters of source code, or empty string if none

This recipe means semantic search matches on intent (via name + AC) and implementation (via source snippet). The 200-char truncation prevents long function bodies from dominating the vector.

### Data Flow Extraction

After parsing, a second pass extracts the type graph from signatures:

1. **For each `consumes` param:** Create TypeNode for param type. If parameterized (e.g., `Promise<User>`), decompose into base + type_param relationships. If union/intersection, decompose into members.
2. **For each `produces`:** Same decomposition for return type.
3. **For each `throws`:** Create TypeNode for thrown type.
4. **For each `defines`:** If entity is a type/interface/class, create TypeNode with `defined_by` pointing back.

### Call Extraction

Regex-based (not AST-based in prototype): `/\b([a-zA-Z_][a-zA-Z0-9_]*)\s*\(/g`

Excludes keywords: `if`, `for`, `while`, `switch`, `catch`, `function`, `return`, `throw`, `new`.

**Note for Rust rewrite:** Consider upgrading to AST-based call extraction using tree-sitter queries for better accuracy. Regex misses method calls (`obj.method()`) and catches false positives.

### Type String Parsing

The prototype's `parseTypeString` handles:
- Simple types: `"string"` → `{base: "string", params: []}`
- Generics: `"Promise<User>"` → `{base: "Promise", params: ["User"]}`
- Unions: `"A | B"` → `{base: "A | B", isUnion: true}`
- Intersections: `"A & B"` → `{base: "A & B", isIntersection: true}`
- Does NOT handle nested generics: `Promise<Map<string, User>>` — known limitation to address

---

## Transaction Pipeline Details

### Commit Pipeline (Full Flow)

```
1. START TRANSACTION
   └─ Create chain (type: transaction, phase: DEFINE)
   └─ Save base_version

2. DEFINE PHASE
   ├─ Validate ADR input (acceptance_criteria non-empty, bugfix needs root_cause)
   ├─ Create or get entity
   ├─ Create ADR linked to entity + chain
   └─ Transition chain → SPECIFY

3. SPECIFY PHASE
   ├─ Validate test_proves coverage:
   │   ├─ Each prove string ≥20 chars
   │   ├─ Each prove is unique prefix of exactly one AC
   │   └─ All AC items have at least one prove
   ├─ Persist test_proves to test_proves table (adr_id + criterion_ordinal + prove_text)
   └─ Transition chain → IMPLEMENT

4. IMPLEMENT PHASE
   ├─ Parse implementation source (must yield ≥1 entity)
   ├─ Extract data flow (types + relationships)
   ├─ Run tests (unless skipTests)
   │   ├─ Write test to temp file
   │   ├─ Execute test runner (vitest / cargo test / etc.)
   │   └─ Parse JSON results
   ├─ If tests fail → entity state = FAILING, return error
   ├─ Update entity source + state
   ├─ Upsert types and relationships
   ├─ Generate + store embedding
   └─ Check for conflicts with other active chains

5. COMMIT
   ├─ If conflicts → chain phase = BLOCKED, return error
   ├─ Create entity snapshot (append-only history)
   ├─ Transition chain → COMMITTED
   ├─ Set committed_at timestamp
   └─ Return success

ROLLBACK (on any failure or explicit abort):
   ├─ Delete created relationships
   ├─ Delete created entities
   ├─ Restore original entity states from TransactionContext
   ├─ Delete created ADR
   └─ Transition chain → ABANDONED
```

### Conflict Detection

Two chains conflict if they both touch the same entity and neither is committed:

```
active_chains = SELECT * FROM chains WHERE phase IN ('DEFINE','SPECIFY','IMPLEMENT','BLOCKED')
for each active_chain != current_chain:
    overlap = chain_entities(current) ∩ chain_entities(other)
    if overlap is non-empty: CONFLICT
```

### `base_version` Semantics

The prototype used `Date.now()` as a fake version — meaningless for conflict detection. In the rewrite, `base_version` is a **monotonic counter** stored in a dedicated table:

```sql
CREATE TABLE storage_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
-- Seeded with: INSERT INTO storage_meta VALUES ('version', '0');
```

- When a chain is created, `base_version` = current `storage_meta.version`
- When a chain is committed, `storage_meta.version` increments by 1, and the new version is stored as `committed_version` on the chain
- Conflict detection checks: has any chain touching overlapping entities been committed with a version > our `base_version`?

```sql
-- Add committed_version to chains for version-based conflict detection
-- (committed_version is set to the new storage_meta.version at commit time)

-- Check 1: Version-based — has anything committed since we started?
SELECT ce.entity_id FROM chains c
  JOIN chain_entities ce ON ce.chain_id = c.id
  WHERE c.phase = 'COMMITTED'
    AND c.committed_version > ?  -- our chain's base_version
    AND ce.entity_id IN (SELECT entity_id FROM chain_entities WHERE chain_id = ?)

-- Check 2: Active overlap — is another in-flight chain touching our entities?
SELECT ce.entity_id FROM chains c
  JOIN chain_entities ce ON ce.chain_id = c.id
  WHERE c.id != ?  -- not our chain
    AND c.phase IN ('DEFINE', 'SPECIFY', 'IMPLEMENT', 'BLOCKED')
    AND ce.entity_id IN (SELECT entity_id FROM chain_entities WHERE chain_id = ?)
```

Both checks run at commit time. Check 1 catches the case where a chain committed between our start and our commit attempt (stale base). Check 2 catches concurrent in-flight chains touching the same entities. Either triggers BLOCKED.

### Savepoints

`createSavepoint()` snapshots the TransactionContext (deep copy). `rollbackToSavepoint()` computes the delta (what was created after the savepoint) and deletes only the delta. This enables partial rollback within a transaction.

### Conflict Resolution Workflow

When a chain is BLOCKED (conflict detected), here's the resolution path:

```
1. DETECT
   — At commit time, conflict detection finds overlapping entity modifications
   — Chain transitions IMPLEMENT → BLOCKED
   — Error response includes: conflicting entity IDs, the chain that committed
     the conflicting changes, and the conflicting chain's ADR summary

2. INSPECT
   — Agent calls aivcs_history({ entity: "conflicting.entity", include: ["diff"] })
   — Sees what changed since the blocked chain's base_version
   — Agent calls aivcs_get({ name: "conflicting.entity", include: ["source", "relationships"] })
   — Sees the current state of the entity (as modified by the other chain)

3. REBASE
   — Agent calls aivcs_commit({ chain_id: "tx_blocked", ... }) or a dedicated rebase
   — System updates chain's base_version to current storage_meta.version
   — System transitions BLOCKED → IMPLEMENT
   — Agent can now re-patch with updated implementation that accounts for
     the other chain's changes

4. RE-COMMIT
   — Agent patches entities as needed (aivcs_patch with chain_id)
   — Agent calls aivcs_commit to promote/finalize
   — If new conflicts detected → back to BLOCKED (rare, means third chain committed)
```

**Key invariant:** The BLOCKED → IMPLEMENT transition (rebase) updates `base_version` but does NOT modify entity source. The agent must decide how to reconcile. This is analogous to `git rebase` requiring manual conflict resolution.

**Auto-resolution (future):** For non-breaking changes (as determined by `aivcs_whatIf`), the system could auto-rebase without agent intervention. Deferred to post-MVP.

### Revert Workflow

Two levels of revert:

**1. Discard uncommitted patches (exploration chain rollback):**
```
aivcs_abandon({ chain_id: "tx_exploration" })
→ Restores all entities to pre-chain state
→ Equivalent to: git checkout -- .
```

**2. Revert a committed change:**
```
# Step 1: Find the snapshot to revert to
aivcs_history({ entity: "auth.login", include: ["chains"] })
→ See chain history, identify the snapshot before the bad commit

# Step 2: Get the old source from entity_snapshots
aivcs_get({ id: "auth.login", include: ["source"] })
# (For now, agent must know the snapshot. Future: aivcs_history with
#  include: ["snapshots"] could return historical source directly.)

# Step 3: Commit the revert through the normal pipeline
aivcs_commit({
  entityName: "auth.login",
  type: "refactor",
  context: "Reverting change from chain tx_abc — introduced regression",
  acceptance_criteria: ["auth.login restores pre-tx_abc behavior"],
  implementationSource: "<source from old snapshot>",
  testSource: "...",
  testProves: ["auth.login restores pre-tx_abc"]
})
```

Reverts are intentionally **not** a special operation — they go through the full commit pipeline with an ADR explaining why the revert is happening. This maintains the "every change has a paper trail" principle. The revert itself becomes a documented decision.

**Future enhancement:** A convenience `aivcs_revert` tool that auto-creates the chain + ADR from a snapshot ID, reducing the manual steps to a single call.

---

## Resolved Decisions (Formerly Open Questions)

### 1. MCP SDK for Rust

**Decision:** Build minimal stdio JSON-RPC transport.

**Rationale:** As of early 2026, no mature, well-maintained Rust MCP SDK exists. The protocol is simple: JSON-RPC 2.0 over stdin/stdout. We need:
- Read JSON-RPC requests from stdin
- Dispatch to tool handlers
- Write JSON-RPC responses to stdout
- Handle `initialize`, `tools/list`, `tools/call`

This is ~200 lines of code. Not worth a dependency.

### 2. Vector Index Choice

**Decision:** Start with brute-force cosine similarity. Add `usearch` when dataset exceeds ~10K entities.

**Rationale:** For typical projects (<5K entities), brute-force cosine similarity over 384-dim vectors is sub-millisecond. The embeddings table stores BLOB data that's loaded into memory on startup. When benchmarks show it's slow, swap in `usearch` — the `EmbeddingBackend` trait + separate `entity_embeddings` table make this a clean swap.

### 3. Project Location

**Decision:** New directory: `/home/josh/ai-vcs-rust/` as a Cargo workspace. The TypeScript prototype stays at `/home/josh/ai-vcs/` for reference.

### 4. Embedding Model

**Decision:** Stick with MiniLM-L6-v2 (384-dim) via `ort` (ONNX Runtime).

**Rationale:** It's small (~80MB), fast, and 384-dim is plenty for code similarity. The `EmbeddingBackend` trait makes it swappable later without touching any other code.

### 5. WASM Target

**Decision:** Defer entirely. Don't design for it, don't constrain for it.

**Rationale:** WASM would prevent us from using `rusqlite` (C dependency), `tree-sitter` (C dependency), and `ort` (C++ dependency). The entire dependency stack assumes native. If we want a VS Code extension later, we'll use the MCP server over stdio — that's the whole point of MCP.

### 6. Branching Model

**Decision:** No branching for SQLite MVP. Full branching in the PostgreSQL collaborative tier.

**Rationale (MVP):** On SQLite, the graph is a single shared state. Two chains cannot modify the same entity concurrently — one gets BLOCKED. For single-agent workflows, this is fine. Use `version_ns` for parallel entity alternatives ("auth.login" v1 and v2 coexist as separate entities).

**Rationale (collaborative tier):** PostgreSQL enables copy-on-write entity branching where branches only store entity overrides, not full copies. Semantic three-way merge uses the type graph to auto-resolve non-conflicting changes that git would flag as textual conflicts. See *Collaborative Feature Tier: Branching* for full spec.

### 7. Remote / Distributed Model

**Decision:** No remote for SQLite MVP. PostgreSQL IS the remote in the collaborative tier.

**Rationale (MVP):** Single agent, single machine, single SQLite file.

**Rationale (collaborative tier):** With PostgreSQL, the database is network-accessible. Multiple agents connect simultaneously. LISTEN/NOTIFY provides real-time event coordination. Advisory locks provide entity-level concurrency. No push/pull protocol needed — the shared database is the single source of truth. See *Collaborative Feature Tier: Multi-Agent Real-Time Coordination*.

### 8. Tagging / Releases

**Decision:** Lightweight tagging in MVP, rich tagging in collaborative tier.

**Rationale (MVP):** `storage_meta` entries: `('tag:v1.0.0', '42')` mapping tag names to version numbers. Trivial, no schema change.

**Rationale (collaborative tier):** Tags become `(name, version, branch_id)` tuples that enable point-in-time graph reconstruction. See *Collaborative Feature Tier* — tagging is implicit in the `branches` schema where `base_version` and `head_version` provide the temporal dimension.

---

## Collaborative Feature Tier (PostgreSQL + pgvector)

The MVP uses SQLite for single-agent local-first operation. This section specifies the collaborative tier: what becomes possible when the storage backend is PostgreSQL + pgvector. These features are designed together because they're interdependent — branching enables MRs, MRs require cross-branch impact analysis, and remote access makes multi-agent collaboration real.

**Why this matters for open source:** Entity-first VCS solves the context window problem for contributing agents. An agent doesn't need to read 10,000 files to contribute to a large project. It searches the entity graph semantically, sees only the entities it needs, makes changes with documented intent (ADR), and opens an MR with automatic impact analysis. A maintainer reviews semantic changes, not 500-line file diffs. The project could have 100,000 entities and a contributing agent only needs context on the 5 it's modifying plus their immediate dependency graph.

### Storage Backend Abstraction

The existing `trait Storage` abstracts storage operations. The PostgreSQL tier adds `PostgresStorage` behind the same trait:

```toml
# config.toml — local mode
[storage]
backend = "sqlite"
db_path = ".aivcs/aivcs.db"

# config.toml — collaborative mode
[storage]
backend = "postgresql"
connection = "postgresql://aivcs:pass@host:5432/myproject"
```

Core logic, MCP tools, parsers, renderers — completely unchanged. Only the storage implementation differs. Branch/merge/MR features are gated on `backend = "postgresql"` — they return `AivcsError::NotSupported` on SQLite.

### 1. Branch-Aware File Snapshots

File snapshots need branch scoping. On branch `feature/oauth`, the rendered `src/auth/login.ts` includes the branch's version of `auth.login`, not main's.

```sql
-- file_snapshots gains branch_id as part of its PK
CREATE TABLE file_snapshots (
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    file_path       TEXT NOT NULL,
    content         TEXT NOT NULL,
    hash            TEXT NOT NULL,
    preamble        TEXT,
    state           TEXT NOT NULL DEFAULT 'snapshot_only' CHECK (state IN (
                        'missing', 'snapshot_only', 'materialized', 'drifted'
                    )),
    generated       INTEGER NOT NULL DEFAULT 0,
    rendered_at     TIMESTAMPTZ NOT NULL,
    materialized_at TIMESTAMPTZ,
    PRIMARY KEY (branch_id, file_path)
);

CREATE INDEX idx_snapshots_branch_state ON file_snapshots(branch_id, state);
```

**Rendering on branch B:**
1. Resolve all entities for the file using branch entity resolution (see Branching below)
2. Cache snapshot with `(branch_id, file_path)` key
3. If a branch entity changes, invalidate that branch's snapshot only

**Lazy staleness:** If main commits changes to entities that branch B hasn't overridden, B's snapshot for that file is technically stale. But since rendering always resolves entities fresh via the branch resolution chain, this is self-correcting — the next render on B produces the correct snapshot. No cross-branch invalidation needed.

### 2. Branching: Copy-on-Write Entity Overlay

Branches are cheap because they only store entities that differ from their parent. Unchanged entities resolve through the parent chain.

```sql
CREATE TABLE branches (
    id              TEXT PRIMARY KEY,
    name            TEXT UNIQUE NOT NULL,        -- "main", "feature/oauth"
    parent_id       TEXT REFERENCES branches(id),-- branched from (null for main)
    base_version    INTEGER NOT NULL,            -- storage_meta.version at branch point
    head_version    INTEGER NOT NULL,            -- latest committed version on this branch
    created_at      TIMESTAMPTZ NOT NULL,
    created_by      TEXT                         -- agent ID
);
-- Seed: INSERT INTO branches VALUES ('br_main', 'main', NULL, 0, 0, now(), NULL);

-- Entity overrides: only stores entities that differ from parent branch
CREATE TABLE branch_entities (
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    entity_id       TEXT NOT NULL,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL,
    parent_id       TEXT,
    source          TEXT,
    state           TEXT NOT NULL,
    version_ns      TEXT,
    file_path       TEXT,
    leading_comments  TEXT,
    trailing_comments TEXT,
    modified_at     TIMESTAMPTZ NOT NULL,
    version         INTEGER NOT NULL,            -- branch-local version when override was created
    PRIMARY KEY (branch_id, entity_id)
);

-- Relationship overrides with tombstone support
CREATE TABLE branch_relationships (
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    from_id         TEXT NOT NULL,
    to_id           TEXT NOT NULL,
    type            TEXT NOT NULL,
    ordinal         INTEGER NOT NULL DEFAULT 0,
    metadata        JSONB,
    deleted         BOOLEAN NOT NULL DEFAULT false, -- tombstone: relationship removed on this branch
    PRIMARY KEY (branch_id, from_id, to_id, type, ordinal)
);

CREATE INDEX idx_branch_entities_name ON branch_entities(branch_id, name);
```

**Entity resolution (reading entity X on branch B):**
```
resolve(entity_id, branch_id):
  1. SELECT * FROM branch_entities WHERE branch_id = B AND entity_id = X
     → if found: return it (branch override)
  2. branch = SELECT parent_id FROM branches WHERE id = B
     → if branch.parent_id is not null: return resolve(X, branch.parent_id)
  3. SELECT * FROM entities WHERE id = X
     → return trunk entity (or null if not found)
```

This is recursive copy-on-write. A branch with 3 changes out of 5,000 entities stores 3 rows, not 5,000.

**Writing on a branch:**

`aivcs_patch` on branch B:
1. Resolve entity X using branch resolution
2. If X not yet in `branch_entities` for B: copy current resolved state → INSERT into `branch_entities`
3. Apply patch to the `branch_entities` row
4. Relationships: same copy-on-write into `branch_relationships`
5. Mark deleted relationships with `deleted = true` (tombstone, not actual DELETE)

**Branch tools:**
```
aivcs_branch({ action: "create", name: "feature/oauth", from?: "main" })
aivcs_branch({ action: "switch", name: "feature/oauth" })
aivcs_branch({ action: "list" })
aivcs_branch({ action: "delete", name: "feature/oauth", force?: bool })
```

### 3. Branch-Scoped Chains

Chains belong to a branch. An exploration chain on `feature/oauth` doesn't appear in `aivcs_status` on `main`.

```sql
ALTER TABLE chains ADD COLUMN branch_id TEXT NOT NULL DEFAULT 'br_main' REFERENCES branches(id);
CREATE INDEX idx_chains_branch ON chains(branch_id, phase);
```

`aivcs_status` filters by current branch. `aivcs_history` in project-log mode shows only the current branch's committed chains.

**Chain scope rules:**
- Exploration chains are tied to a branch — they can't move between branches
- Transaction chains commit on their branch only
- Propagation chains (ingests) target a specific branch
- Merge chains (see below) span two branches

### 4. Merge Chains

A merge is a first-class operation with its own chain type, recording what happened and why.

```sql
-- Chain type gains 'merge'
-- CHECK (type IN ('transaction', 'propagation', 'exploration', 'merge'))

CREATE TABLE merge_metadata (
    chain_id        TEXT PRIMARY KEY REFERENCES chains(id) ON DELETE CASCADE,
    source_branch   TEXT NOT NULL REFERENCES branches(id),
    target_branch   TEXT NOT NULL REFERENCES branches(id),
    mr_id           TEXT REFERENCES merge_requests(id),  -- linked MR (if any)
    strategy        TEXT NOT NULL CHECK (strategy IN ('auto', 'manual', 'mixed')),
    auto_resolved   INTEGER NOT NULL DEFAULT 0,          -- entities auto-merged
    manual_resolved INTEGER NOT NULL DEFAULT 0           -- entities manually resolved
);
```

**Semantic three-way merge:**

When merging branch A into main:

```
For each entity E overridden on branch A (in branch_entities):
    base    = entity state at A.base_version (from entity_snapshots)
    theirs  = entity state on main (current trunk)
    ours    = entity state on branch A (branch_entities override)

    if theirs == base:
        → main hasn't changed E since branch point
        → fast-forward: apply ours to main (trivial merge)
    elif ours == base:
        → branch hasn't actually changed E (override is identical to base)
        → skip (no-op)
    else:
        → both sides changed E — need semantic merge
        → run whatIf(E, ours.source) against theirs to assess compatibility
        → if no breaking contract changes AND changes are in different aspects:
            auto-merge (combine signature changes + body changes)
        → else:
            conflict — require manual resolution
```

**What "different aspects" means:**
The entity graph knows more than text. It can detect:
- Signature change vs body-only change (parameter list vs implementation)
- Additive change vs breaking change (new optional param vs removed param)
- Documentation change vs logic change (leading_comments vs source)

If branch A added a parameter and branch B fixed a bug in the body, the source texts conflict at the text level but are semantically compatible. AI-VCS can auto-merge them because it understands the contract boundaries. Git can never do this.

### 5. Branch-Aware Semantic Search (pgvector)

Embeddings need branch resolution. Search on branch B should find branch B's version of entities, not main's.

```sql
-- Embeddings gain branch_id
CREATE TABLE entity_embeddings (
    entity_id       TEXT NOT NULL,
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    embedding       vector(384) NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (entity_id, branch_id)
);

-- HNSW index for fast ANN search
CREATE INDEX idx_embeddings_vector ON entity_embeddings
    USING hnsw (embedding vector_cosine_ops);
```

**Branch-aware search query:**
```sql
-- Search on branch B: prefer B's embeddings, fall back to main
WITH branch_embeddings AS (
    SELECT entity_id, embedding
    FROM entity_embeddings
    WHERE branch_id = $branch_id
    UNION ALL
    SELECT entity_id, embedding
    FROM entity_embeddings
    WHERE branch_id = 'br_main'
      AND entity_id NOT IN (
          SELECT entity_id FROM entity_embeddings WHERE branch_id = $branch_id
      )
)
SELECT entity_id, embedding <=> $query_vector AS distance
FROM branch_embeddings
ORDER BY distance
LIMIT $limit;
```

Branch-modified entities get updated embeddings in `branch_entities` + `entity_embeddings` for the branch. Unmodified entities share main's embeddings. The CTE merges them with branch-wins priority.

### 6. Merge Requests

This is where entity-first VCS transforms collaboration. A Merge Request in AI-VCS is fundamentally different from a Pull Request in git.

**A git PR is:** a diff of text files, reviewed line by line, with comments attached to lines.

**An AI-VCS MR is:** a semantic changeset with documented intent, automatic impact analysis, proven test coverage, and entity-scoped review.

```sql
CREATE TABLE merge_requests (
    id              TEXT PRIMARY KEY,
    source_branch   TEXT NOT NULL REFERENCES branches(id),
    target_branch   TEXT NOT NULL REFERENCES branches(id),
    title           TEXT NOT NULL,
    description     TEXT,
    status          TEXT NOT NULL DEFAULT 'draft' CHECK (status IN (
                        'draft', 'open', 'reviewing', 'approved', 'merged', 'closed'
                    )),
    author          TEXT NOT NULL,               -- agent or human ID
    created_at      TIMESTAMPTZ NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    merged_at       TIMESTAMPTZ,
    merged_by       TEXT,
    merge_chain_id  TEXT REFERENCES chains(id)   -- the merge chain (set when merged)
);

CREATE TABLE mr_reviews (
    id              TEXT PRIMARY KEY,
    mr_id           TEXT NOT NULL REFERENCES merge_requests(id) ON DELETE CASCADE,
    reviewer        TEXT NOT NULL,               -- agent or human ID
    verdict         TEXT NOT NULL CHECK (verdict IN (
                        'approve', 'request_changes', 'comment'
                    )),
    comment         TEXT,
    entity_id       TEXT,                        -- scoped to specific entity (null = general)
    created_at      TIMESTAMPTZ NOT NULL
);

CREATE TABLE mr_checks (
    id              TEXT PRIMARY KEY,
    mr_id           TEXT NOT NULL REFERENCES merge_requests(id) ON DELETE CASCADE,
    check_type      TEXT NOT NULL CHECK (check_type IN (
                        'impact_analysis', 'test_coverage', 'ac_coverage',
                        'type_safety', 'breaking_changes', 'custom'
                    )),
    status          TEXT NOT NULL CHECK (status IN ('pending', 'passed', 'failed', 'warning')),
    summary         TEXT NOT NULL,               -- human-readable one-liner
    details         JSONB,                       -- check-specific structured results
    run_at          TIMESTAMPTZ NOT NULL
);

CREATE INDEX idx_mr_source ON merge_requests(source_branch);
CREATE INDEX idx_mr_target ON merge_requests(target_branch);
CREATE INDEX idx_mr_status ON merge_requests(status);
CREATE INDEX idx_mr_reviews ON mr_reviews(mr_id);
CREATE INDEX idx_mr_checks ON mr_checks(mr_id);
```

#### MR Content: What an Agent or Human Sees

When an MR is opened, the system auto-generates a rich summary. This is the core of the collaboration model.

**Entity Changeset** (replaces file diff):
```
entities:
  added:
    - auth.oauth          (function)  — "Handle OAuth 2.0 authorization flow"
    - auth.oauthCallback  (function)  — "Process OAuth provider callback"
    - auth.OAuthConfig    (type)      — "Configuration for OAuth providers"
  modified:
    - auth.login          (function)  — added optional `provider` parameter
  deprecated: []
  deleted: []
```

Each entry links to the entity's ADR (why it was changed), acceptance criteria (what "done" means), and test_proves (proof it's tested).

**Semantic Diff** (per modified entity):
```
auth.login:
  signature:
    before: login(user: string, pass: string): string
    after:  login(user: string, pass: string, provider?: OAuthProvider): AuthResult
    changes:
      - parameter added: provider (optional, non-breaking)
      - return type changed: string → AuthResult (BREAKING)
  relationships:
    added:   consumes → OAuthProvider, produces → AuthResult
    removed: produces → string
  adr: "Support OAuth providers alongside password auth"
  test_coverage: 3/3 acceptance criteria proven
```

**Impact Analysis** (automatic cross-branch whatIf):
```
impact:
  breaking_changes: 1
    - auth.login return type changed (string → AuthResult)
      affected_callers: 4 (routes.authHandler, middleware.requireAuth, ...)
      auto_fixable: 3 (return type unwrap)
      requires_manual: 1 (middleware.requireAuth uses string comparison)
  non_breaking_changes: 1
    - auth.login new optional parameter (no callers affected)
  risk_score: 0.45 (medium)
  risk: "medium — 1 breaking change affects 4 callers, 1 requires manual fix"
```

**Auto-Generated Checks:**
```
checks:
  ✅ ac_coverage      — All acceptance criteria have test_proves coverage
  ✅ test_coverage    — All tests pass on source branch
  ⚠️ impact_analysis  — 1 breaking change, 4 affected callers
  ⚠️ type_safety      — Return type change requires caller updates
  ✅ no_drift         — No drifted files on source branch
```

#### MR Tool Contract

```
aivcs_mr({
    action: "create" | "get" | "update" | "review" | "merge" | "close" | "list",

    --- create ---
    source?: string,         -- source branch name (default: current branch)
    target?: string,         -- target branch name (default: main)
    title?: string,
    description?: string,

    --- get ---
    mr_id?: string,          -- MR to fetch (with full changeset + checks)

    --- update ---
    mr_id?: string,
    title?: string,
    description?: string,
    status?: string,         -- "draft" → "open", "open" → "reviewing", etc.

    --- review ---
    mr_id?: string,
    verdict?: string,        -- "approve", "request_changes", "comment"
    comment?: string,
    entity?: string,         -- scope review to specific entity (optional)

    --- merge ---
    mr_id?: string,
    strategy?: string,       -- "auto" | "manual" (default: "auto")

    --- list ---
    status?: string,         -- filter by status
    author?: string,         -- filter by author
    branch?: string,         -- filter by source or target branch
})
```

**`aivcs_mr` create behavior:**
1. Create MR record
2. Compute entity changeset (diff branch_entities against target)
3. Run all auto-checks:
   - Impact analysis (whatIf for each modified entity against target branch)
   - AC coverage (all ADRs have test_proves)
   - Test pass status (run tests on source branch)
   - Type safety (no dangling type references)
   - Breaking change detection
4. Store check results
5. Return MR with full summary

**`aivcs_mr` get behavior:**
Returns the full MR view described above. This is what both agents and humans see. For an agent with a small context window, this is a complete, self-contained description of the proposed changes — no need to read thousands of lines of diff.

**`aivcs_mr` merge behavior:**
1. Verify status is "approved" (at least one approve review, no pending request_changes)
2. Re-run all checks (state may have changed since MR was opened)
3. Perform semantic three-way merge (see Merge Chains above)
4. If conflicts: return conflict list, set status to "reviewing"
5. If clean: create merge chain, apply changes to target, set status to "merged"

#### MR Rendering for Different Audiences

**For AI agents (MCP tool response):**
The JSON response from `aivcs_mr get` contains everything: entity changeset, semantic diffs, impact analysis, checks, reviews. An agent can review an MR without loading the full project — the MR is self-contained context.

**For humans (CLI / web UI):**
```
aivcs mr show mr_123

  MR #123: Add OAuth Support
  feature/oauth → main | by agent-claude-7 | 2 days ago
  Status: reviewing (1 approve, 1 request_changes)

  Changeset:
    + auth.oauth          (function)   — OAuth 2.0 authorization flow
    + auth.oauthCallback  (function)   — OAuth callback handler
    + auth.OAuthConfig    (type)       — Provider configuration
    ~ auth.login          (function)   — added provider param, changed return type

  Checks:
    ✅ AC Coverage        All 5 criteria proven
    ✅ Tests              All pass
    ⚠️ Impact             1 breaking change → 4 callers
    ⚠️ Type Safety        Return type change needs propagation

  Reviews:
    ✅ agent-riker: "Approve — clean separation of concerns"
    ❌ agent-bill:  "Request changes on auth.login — return type break
                     needs a migration path" (scoped to auth.login)
```

**For web UI (future):**
Render file diffs as a compatibility view (materialize both branches, diff the files). But the primary review surface is always the semantic view — entity cards, relationship graphs, impact summaries. The file diff is a derived convenience, not the source of truth.

#### Why This Changes OSS

Consider a project with 50,000 entities. An agent with a 100K context window wants to fix a bug:

1. `aivcs_search({ query: "rate limiting for API endpoints" })` → finds `api.rateLimiter` and 3 related entities
2. `aivcs_get({ name: "api.rateLimiter", include: ["all"] })` → sees source, ADR, relationships, tests. ~2K tokens.
3. `aivcs_whatIf({ entity: "api.rateLimiter", proposedSource: "..." })` → sees 5 affected callers. ~1K tokens.
4. Creates branch, patches, commits, opens MR. Total context used: ~10K tokens.

The agent never needed to see the other 49,995 entities. The graph gave it exactly the context it needed. The MR gives the maintainer a semantic review surface. The impact analysis proves the change is safe. The test_proves prove the criteria are met.

This is not possible with git. A git-based agent would need to clone the repo, read files to find the relevant code, guess at dependencies by grepping imports, and submit a PR that the maintainer reviews line by line. The context requirements are 10-100x higher.

### Multi-Agent Real-Time Coordination

With PostgreSQL as the shared backend, agents can coordinate in real time:

```sql
-- Agent sessions: who's working on what
CREATE TABLE agent_sessions (
    agent_id        TEXT PRIMARY KEY,
    branch_id       TEXT REFERENCES branches(id),
    connected_at    TIMESTAMPTZ NOT NULL,
    last_active     TIMESTAMPTZ NOT NULL,
    status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN (
                        'active', 'idle', 'disconnected'
                    ))
);

-- Add agent identity to chains
ALTER TABLE chains ADD COLUMN agent_id TEXT;
```

**LISTEN/NOTIFY for real-time events:**
```sql
-- Emitted by the system:
NOTIFY aivcs_chain_committed, '{"chain_id":"tx_abc","branch":"main","entities":["auth.login"],"agent":"claude-7"}';
NOTIFY aivcs_mr_opened,       '{"mr_id":"mr_123","source":"feature/oauth","author":"claude-7"}';
NOTIFY aivcs_mr_reviewed,     '{"mr_id":"mr_123","reviewer":"riker","verdict":"approve"}';
NOTIFY aivcs_entity_locked,   '{"entity":"auth.login","branch":"feature/oauth","agent":"claude-7"}';
NOTIFY aivcs_drift_detected,  '{"path":"src/auth/login.ts","branch":"main"}';

-- Agents subscribe:
LISTEN aivcs_chain_committed;
LISTEN aivcs_mr_reviewed;
```

Agents become aware of each other's work without polling. When Agent A commits changes to `auth.login` on main, Agent B (working on a branch that touches `auth.login`) gets notified and can proactively rebase.

**Entity-level advisory locks:**
```sql
-- When aivcs_patch starts on a branch:
SELECT pg_advisory_lock(hashtext(entity_id || branch_id));
-- ... apply patch ...
SELECT pg_advisory_unlock(hashtext(entity_id || branch_id));
```

Prevents two agents from patching the same entity on the same branch simultaneously. Different branches: no lock contention (they write to different `branch_entities` rows).

---

*"Someone has to build the infrastructure. Might as well be me." — Bill*
