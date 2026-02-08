use rusqlite::Connection;

use crate::error::{AivcsError, Result};

/// A single migration step.
struct Migration {
    version: u32,
    description: &'static str,
    sql: &'static str,
}

/// All migrations in order. Add new migrations to the end.
const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        description: "Initial schema: entities, types, relationships, chains, ADRs, snapshots",
        sql: include_str!("../../../../migrations/001_initial.sql"),
    },
    Migration {
        version: 2,
        description: "Add intent field to entities and entity_snapshots",
        sql: include_str!("../../../../migrations/002_add_intent.sql"),
    },
    Migration {
        version: 3,
        description: "Add author field to chains",
        sql: include_str!("../../../../migrations/003_add_author.sql"),
    },
    Migration {
        version: 4,
        description: "Add extends to relationship type constraint",
        sql: include_str!("../../../../migrations/004_add_extends_relationship.sql"),
    },
    Migration {
        version: 5,
        description: "Add file to entity kind constraint",
        sql: include_str!("../../../../migrations/005_add_file_entity_kind.sql"),
    },
];

/// Run all pending migrations on the given connection.
/// Creates the schema_version table if it doesn't exist.
pub fn run_migrations(conn: &Connection) -> Result<()> {
    // Ensure schema_version table exists
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version     INTEGER PRIMARY KEY,
            applied_at  INTEGER NOT NULL,
            description TEXT NOT NULL
        );",
    )?;

    let current_version: u32 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

    for migration in MIGRATIONS {
        if migration.version <= current_version {
            continue;
        }

        // Temporarily disable foreign keys for table-recreation migrations.
        // PRAGMA foreign_keys can't be changed inside a transaction, so we
        // toggle it outside, run the migration in a transaction, then re-enable.
        conn.execute_batch("PRAGMA foreign_keys = OFF;")?;

        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(migration.sql).map_err(|e| {
            AivcsError::MigrationFailed {
                version: migration.version,
                reason: e.to_string(),
            }
        })?;

        let now = chrono::Utc::now().timestamp_millis();
        tx.execute(
            "INSERT INTO schema_version (version, applied_at, description) VALUES (?1, ?2, ?3)",
            rusqlite::params![migration.version, now, migration.description],
        )?;

        tx.commit()?;

        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migrations_run_on_fresh_db() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        run_migrations(&conn).unwrap();

        let version: u32 = conn
            .query_row("SELECT MAX(version) FROM schema_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 5);
    }

    #[test]
    fn test_migrations_are_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        run_migrations(&conn).unwrap();
        run_migrations(&conn).unwrap(); // should be a no-op

        let count: u32 = conn
            .query_row("SELECT COUNT(*) FROM schema_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 5);
    }
}
