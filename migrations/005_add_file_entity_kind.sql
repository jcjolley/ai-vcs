-- Migration 005: Add 'file' to entities kind CHECK constraint.
-- SQLite doesn't support ALTER TABLE to modify constraints, so we must
-- recreate the table with the updated CHECK.

-- Step 1: Create new table with updated CHECK constraint
CREATE TABLE entities_new (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN (
                    'function', 'class', 'module', 'method', 'type', 'test', 'macro', 'file'
                )),
    parent_id   TEXT REFERENCES entities(id),
    source      TEXT,
    state       TEXT NOT NULL DEFAULT 'DEFINED' CHECK (state IN (
                    'DEFINED', 'SPECIFIED', 'IMPLEMENTED', 'FAILING', 'DEPRECATED'
                )),
    version_ns  TEXT,
    file_path   TEXT,
    intent      TEXT,
    leading_comments  TEXT,
    trailing_comments TEXT,
    created_at  INTEGER NOT NULL,
    modified_at INTEGER NOT NULL
);

-- Step 2: Copy existing data
INSERT INTO entities_new SELECT * FROM entities;

-- Step 3: Drop old table
DROP TABLE entities;

-- Step 4: Rename new table
ALTER TABLE entities_new RENAME TO entities;

-- Step 5: Recreate indexes
CREATE UNIQUE INDEX idx_entity_name_ns ON entities(name, version_ns);
CREATE INDEX idx_entity_kind       ON entities(kind);
CREATE INDEX idx_entity_file       ON entities(file_path);
CREATE INDEX idx_entity_parent     ON entities(parent_id);
