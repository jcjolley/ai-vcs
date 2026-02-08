-- Migration 004: Add 'extends' to relationships type CHECK constraint.
-- SQLite doesn't support ALTER TABLE to modify constraints, so we must
-- recreate the table with the updated CHECK.

-- Step 1: Create new table with updated CHECK constraint
CREATE TABLE relationships_new (
    from_id     TEXT NOT NULL,
    to_id       TEXT NOT NULL,
    type        TEXT NOT NULL CHECK (type IN (
                    'calls', 'implements', 'extends', 'tested_by', 'contains', 'imports', 'documents', 'exports',
                    'consumes', 'produces', 'throws', 'defines',
                    'generic_of', 'type_param', 'union_of', 'intersection_of', 'field_of'
                )),
    ordinal     INTEGER NOT NULL DEFAULT 0,
    metadata    TEXT,
    PRIMARY KEY (from_id, to_id, type, ordinal)
);

-- Step 2: Copy existing data
INSERT INTO relationships_new SELECT * FROM relationships;

-- Step 3: Drop old table
DROP TABLE relationships;

-- Step 4: Rename new table
ALTER TABLE relationships_new RENAME TO relationships;

-- Step 5: Recreate indexes
CREATE INDEX idx_rel_from      ON relationships(from_id);
CREATE INDEX idx_rel_to        ON relationships(to_id);
CREATE INDEX idx_rel_from_type ON relationships(from_id, type);
CREATE INDEX idx_rel_to_type   ON relationships(to_id, type);
