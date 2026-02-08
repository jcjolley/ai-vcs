//! PostgreSQL migration runner for AI-VCS.
//!
//! Mirrors the SQLite migration runner pattern but uses the `tokio-postgres` crate.
//! All tables live in the `aivcs` schema within the target database.

#![cfg(feature = "postgresql")]

use deadpool_postgres::Client;

use crate::error::{AivcsError, Result};

/// A single migration step.
struct Migration {
    version: u32,
    description: &'static str,
    sql: &'static str,
}

/// All PostgreSQL migrations in order.
const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        description: "Initial schema (consolidated from SQLite migrations 001-005)",
        sql: include_str!("../../../../migrations/pg/001_initial.sql"),
    },
];

/// Run all pending migrations on the given PostgreSQL connection.
///
/// Creates the schema and schema_version table if they don't exist.
/// Each migration runs in its own transaction.
pub async fn run_pg_migrations(client: &mut Client, schema: &str) -> Result<()> {
    // Ensure pgvector extension is available (installed DB-wide, not per-schema)
    client
        .execute("CREATE EXTENSION IF NOT EXISTS vector", &[])
        .await
        .map_err(pg_err)?;

    // Ensure schema exists
    client
        .execute(
            &format!("CREATE SCHEMA IF NOT EXISTS {}", schema),
            &[],
        )
        .await
        .map_err(pg_err)?;

    // Set search path for this session (include public for pgvector types)
    client
        .execute(&format!("SET search_path TO {}, public", schema), &[])
        .await
        .map_err(pg_err)?;

    // Ensure schema_version table exists
    client
        .execute(
            "CREATE TABLE IF NOT EXISTS schema_version (
                version     INTEGER PRIMARY KEY,
                applied_at  BIGINT NOT NULL,
                description TEXT NOT NULL
            )",
            &[],
        )
        .await
        .map_err(pg_err)?;

    // Get current version
    let current_version: i32 = client
        .query_one(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            &[],
        )
        .await
        .map_err(pg_err)?
        .get(0);

    for migration in MIGRATIONS {
        if migration.version as i32 <= current_version {
            continue;
        }

        // Run migration in a transaction
        let tx = client.transaction().await.map_err(pg_err)?;

        // Set search path inside transaction too (include public for pgvector types)
        tx.execute(&format!("SET search_path TO {}, public", schema), &[])
            .await
            .map_err(pg_err)?;

        tx.batch_execute(migration.sql).await.map_err(|e| {
            AivcsError::MigrationFailed {
                version: migration.version,
                reason: format!("{:?}", e),
            }
        })?;

        // The initial migration already inserts into schema_version,
        // so only insert for subsequent migrations
        if migration.version > 1 {
            let now = chrono::Utc::now().timestamp_millis();
            tx.execute(
                "INSERT INTO schema_version (version, applied_at, description) VALUES ($1, $2, $3)",
                &[&(migration.version as i32), &now, &migration.description],
            )
            .await
            .map_err(pg_err)?;
        }

        tx.commit().await.map_err(pg_err)?;
    }

    Ok(())
}

/// Convert a tokio-postgres error to our error type.
fn pg_err(e: tokio_postgres::Error) -> AivcsError {
    AivcsError::PostgresDatabase(e.to_string())
}
