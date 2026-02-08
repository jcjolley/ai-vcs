-- ============================================================
-- AI-VCS PostgreSQL Schema (consolidated from SQLite migrations 001-005)
-- Lives in the 'aivcs' schema within bobiverse_memory database
-- ============================================================

-- Schema creation and search_path are handled by pg_migrations.rs
-- This migration runs within a transaction with search_path already set.

-- ============================================================
-- ENTITIES — The fundamental unit. Functions, classes, types, etc.
-- ============================================================
CREATE TABLE entities (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN (
                    'function', 'class', 'module', 'method', 'type', 'test', 'macro', 'file'
                )),
    parent_id   TEXT REFERENCES entities(id) ON DELETE SET NULL,
    source      TEXT,
    state       TEXT NOT NULL DEFAULT 'DEFINED' CHECK (state IN (
                    'DEFINED', 'SPECIFIED', 'IMPLEMENTED', 'FAILING', 'DEPRECATED'
                )),
    version_ns  TEXT,
    file_path   TEXT,
    intent      TEXT,
    leading_comments  TEXT,
    trailing_comments TEXT,
    created_at  BIGINT NOT NULL,
    modified_at BIGINT NOT NULL,
    UNIQUE(name, version_ns)
);

CREATE INDEX idx_entities_kind      ON entities(kind);
CREATE INDEX idx_entities_state     ON entities(state);
CREATE INDEX idx_entities_parent    ON entities(parent_id);
CREATE INDEX idx_entities_file_path ON entities(file_path);

-- ============================================================
-- ENTITY_PREVIOUS_NAMES — Rename history
-- ============================================================
CREATE TABLE entity_previous_names (
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    renamed_at  BIGINT NOT NULL,
    PRIMARY KEY (entity_id, name, renamed_at)
);

-- ============================================================
-- TYPE_NODES — First-class type system nodes
-- ============================================================
CREATE TABLE type_nodes (
    id          TEXT PRIMARY KEY,
    kind        TEXT NOT NULL CHECK (kind IN (
                    'primitive', 'defined', 'parameterized', 'structural',
                    'external', 'union', 'intersection'
                )),
    language    TEXT,
    defined_by  TEXT REFERENCES entities(id) ON DELETE SET NULL,
    package     TEXT,
    version     TEXT,
    created_at  BIGINT NOT NULL
);

CREATE INDEX idx_types_kind       ON type_nodes(kind);
CREATE INDEX idx_types_language   ON type_nodes(language);
CREATE INDEX idx_types_defined_by ON type_nodes(defined_by);

-- ============================================================
-- RELATIONSHIPS — Graph edges between entities and/or types
-- ============================================================
CREATE TABLE relationships (
    from_id     TEXT NOT NULL,
    to_id       TEXT NOT NULL,
    type        TEXT NOT NULL CHECK (type IN (
                    'calls', 'implements', 'extends', 'tested_by', 'contains', 'imports', 'documents', 'exports',
                    'consumes', 'produces', 'throws', 'defines',
                    'generic_of', 'type_param', 'union_of', 'intersection_of', 'field_of'
                )),
    ordinal     INTEGER NOT NULL DEFAULT 0,
    metadata    JSONB,
    PRIMARY KEY (from_id, to_id, type, ordinal)
);

CREATE INDEX idx_rel_from      ON relationships(from_id);
CREATE INDEX idx_rel_to        ON relationships(to_id);
CREATE INDEX idx_rel_from_type ON relationships(from_id, type);
CREATE INDEX idx_rel_to_type   ON relationships(to_id, type);

-- ============================================================
-- CHAINS — Transaction/change tracking
-- ============================================================
CREATE TABLE chains (
    id            TEXT PRIMARY KEY,
    type          TEXT NOT NULL CHECK (type IN ('transaction', 'propagation', 'exploration')),
    name          TEXT NOT NULL,
    phase         TEXT NOT NULL DEFAULT 'DEFINE' CHECK (phase IN (
                      'DEFINE', 'SPECIFY', 'IMPLEMENT', 'COMMITTED', 'ABANDONED', 'BLOCKED'
                  )),
    author        TEXT,
    adr_id        TEXT,
    started_at    BIGINT NOT NULL,
    committed_at  BIGINT,
    base_version  BIGINT NOT NULL,
    committed_version BIGINT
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
-- ADRS — Architecture Decision Records
-- ============================================================
CREATE TABLE adrs (
    id          TEXT PRIMARY KEY,
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    chain_id    TEXT NOT NULL REFERENCES chains(id) ON DELETE CASCADE,
    type        TEXT NOT NULL CHECK (type IN (
                    'feature', 'bugfix', 'refactor', 'typo', 'test', 'docs'
                )),
    context     TEXT,
    root_cause  TEXT,
    created_at  BIGINT NOT NULL
);

CREATE INDEX idx_adrs_entity ON adrs(entity_id);
CREATE INDEX idx_adrs_chain  ON adrs(chain_id);

-- ============================================================
-- ADR_ACCEPTANCE_CRITERIA
-- ============================================================
CREATE TABLE adr_acceptance_criteria (
    adr_id      TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    criterion   TEXT NOT NULL,
    PRIMARY KEY (adr_id, ordinal)
);

-- ============================================================
-- ADR_ALTERNATIVES
-- ============================================================
CREATE TABLE adr_alternatives (
    adr_id      TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    option_text TEXT NOT NULL,
    rejected    TEXT NOT NULL,
    PRIMARY KEY (adr_id, ordinal)
);

-- ============================================================
-- ADR_CONSEQUENCES
-- ============================================================
CREATE TABLE adr_consequences (
    adr_id      TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    consequence TEXT NOT NULL,
    PRIMARY KEY (adr_id, ordinal)
);

-- ============================================================
-- TEST_PROVES
-- ============================================================
CREATE TABLE test_proves (
    adr_id              TEXT NOT NULL REFERENCES adrs(id) ON DELETE CASCADE,
    criterion_ordinal   INTEGER NOT NULL,
    prove_text          TEXT NOT NULL,
    test_entity_id      TEXT REFERENCES entities(id) ON DELETE SET NULL,
    PRIMARY KEY (adr_id, criterion_ordinal, prove_text)
);

-- ============================================================
-- ENTITY_EMBEDDINGS — pgvector for semantic search
-- ============================================================
CREATE TABLE entity_embeddings (
    entity_id   TEXT PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
    embedding   vector(384) NOT NULL,
    updated_at  BIGINT NOT NULL
);

-- HNSW index for fast approximate nearest-neighbor search
CREATE INDEX idx_embeddings_hnsw ON entity_embeddings
    USING hnsw (embedding vector_cosine_ops)
    WITH (m = 16, ef_construction = 64);

-- ============================================================
-- FILE_SNAPSHOTS — Cached rendered file content
-- ============================================================
CREATE TABLE file_snapshots (
    file_path       TEXT PRIMARY KEY,
    content         TEXT NOT NULL,
    hash            TEXT NOT NULL,
    preamble        TEXT,
    state           TEXT NOT NULL DEFAULT 'snapshot_only' CHECK (state IN (
                        'missing', 'snapshot_only', 'materialized', 'drifted'
                    )),
    generated       BOOLEAN NOT NULL DEFAULT false,
    rendered_at     BIGINT NOT NULL,
    materialized_at BIGINT
);

CREATE INDEX idx_snapshots_state ON file_snapshots(state);

-- ============================================================
-- ENTITY_SNAPSHOTS — Append-only version history
-- ============================================================
CREATE TABLE entity_snapshots (
    id          TEXT PRIMARY KEY,
    entity_id   TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    chain_id    TEXT NOT NULL REFERENCES chains(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL,
    state       TEXT NOT NULL,
    source      TEXT,
    file_path   TEXT,
    version_ns  TEXT,
    intent      TEXT,
    snapshot_at BIGINT NOT NULL
);

CREATE INDEX idx_entity_snapshots_entity ON entity_snapshots(entity_id);
CREATE INDEX idx_entity_snapshots_chain  ON entity_snapshots(chain_id);
CREATE INDEX idx_entity_snapshots_time   ON entity_snapshots(entity_id, snapshot_at);

-- ============================================================
-- STORAGE_META — Key-value store for global state
-- ============================================================
CREATE TABLE storage_meta (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL
);

-- Seed the version counter
INSERT INTO storage_meta (key, value) VALUES ('version', '0');

-- schema_version table is created by pg_migrations.rs before running this migration.
-- Record this migration.
INSERT INTO schema_version (version, applied_at, description)
VALUES (1, EXTRACT(EPOCH FROM NOW())::BIGINT * 1000, 'Initial schema (consolidated from SQLite migrations 001-005)');
