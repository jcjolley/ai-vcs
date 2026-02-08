use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

use async_trait::async_trait;
use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::storage::migrations;
use crate::storage::Storage;

/// SQLite-backed storage for AI-VCS.
pub struct SqliteStorage {
    conn: tokio_rusqlite::Connection,
}

/// Helper: wrap a closure body that returns `Result<T, AivcsError>` into one that
/// returns `Result<T, tokio_rusqlite::Error>`, as required by `conn.call()`.
macro_rules! call {
    ($conn:expr, $body:expr) => {
        $conn
            .call(move |conn| ($body)(conn).map_err(tokio_rusqlite::Error::from))
            .await
            .map_err(AivcsError::from)
    };
}

impl SqliteStorage {
    /// Open (or create) a database at the given path.
    pub async fn open(path: &Path) -> Result<Self> {
        let path = path.to_path_buf();
        let conn = tokio_rusqlite::Connection::open(path)
            .await
            .map_err(AivcsError::from)?;
        Self::configure_and_migrate(conn).await
    }

    /// Create an in-memory database (for tests).
    pub async fn open_in_memory() -> Result<Self> {
        let conn = tokio_rusqlite::Connection::open_in_memory()
            .await
            .map_err(AivcsError::from)?;
        Self::configure_and_migrate(conn).await
    }

    async fn configure_and_migrate(conn: tokio_rusqlite::Connection) -> Result<Self> {
        conn.call(|conn| {
            conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA foreign_keys = ON;
                 PRAGMA busy_timeout = 5000;",
            )?;
            migrations::run_migrations(conn).map_err(tokio_rusqlite::Error::from)?;
            Ok(())
        })
        .await
        .map_err(AivcsError::from)?;
        Ok(Self { conn })
    }

    fn now_ms() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    fn new_id(prefix: &str) -> String {
        format!("{}_{}", prefix, ulid::Ulid::new())
    }
}

// ================================================================
// Storage trait implementation — all methods delegate to conn.call()
// ================================================================

#[async_trait]
impl Storage for SqliteStorage {
    async fn get_version(&self) -> Result<i64> {
        call!(self.conn, |conn: &mut Connection| -> Result<i64> {
            let v: String = conn.query_row(
                "SELECT value FROM storage_meta WHERE key = 'version'",
                [],
                |row| row.get(0),
            )?;
            Ok(v.parse::<i64>().unwrap_or(0))
        })
    }

    async fn increment_version(&self) -> Result<i64> {
        call!(self.conn, |conn: &mut Connection| -> Result<i64> {
            let v: String = conn.query_row(
                "SELECT value FROM storage_meta WHERE key = 'version'",
                [],
                |row| row.get(0),
            )?;
            let current = v.parse::<i64>().unwrap_or(0);
            let next = current + 1;
            conn.execute(
                "UPDATE storage_meta SET value = ?1 WHERE key = 'version'",
                params![next.to_string()],
            )?;
            Ok(next)
        })
    }

    async fn create_entity(&self, input: EntityInput) -> Result<Entity> {
        call!(self.conn, move |conn: &mut Connection| -> Result<Entity> {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM entities WHERE name = ?1 AND version_ns IS ?2)",
                params![input.name, input.version_ns],
                |row| row.get(0),
            )?;
            if exists {
                return Err(AivcsError::DuplicateEntityName(input.name));
            }

            let id = SqliteStorage::new_id("ent");
            let now = SqliteStorage::now_ms();

            conn.execute(
                "INSERT INTO entities (id, name, kind, parent_id, source, state, version_ns, file_path, intent, created_at, modified_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'DEFINED', ?6, ?7, ?8, ?9, ?10)",
                params![
                    id, input.name, input.kind.as_str(), input.parent_id, input.source,
                    input.version_ns, input.file_path, input.intent, now, now,
                ],
            )?;

            conn.query_row(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE id = ?1",
                params![id],
                row_to_entity,
            )
            .map_err(Into::into)
        })
    }

    async fn get_entity(&self, id: &str) -> Result<Option<Entity>> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<Entity>> {
            conn.query_row(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE id = ?1",
                params![id],
                row_to_entity,
            )
            .optional()
            .map_err(Into::into)
        })
    }

    async fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>> {
        let name = name.to_string();
        let version_ns = version_ns.map(|s| s.to_string());
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<Entity>> {
            conn.query_row(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE name = ?1 AND version_ns IS ?2",
                params![name, version_ns],
                row_to_entity,
            )
            .optional()
            .map_err(Into::into)
        })
    }

    async fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Entity> {
            let existing = conn
                .query_row(
                    "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                            intent, leading_comments, trailing_comments, created_at, modified_at
                     FROM entities WHERE id = ?1",
                    params![id],
                    row_to_entity,
                )
                .optional()?
                .ok_or_else(|| AivcsError::EntityNotFound(id.clone()))?;

            if let Some(new_state) = updates.state {
                if new_state != existing.state && !existing.state.can_transition_to(new_state) {
                    return Err(AivcsError::InvalidEntityTransition {
                        from: existing.state.as_str().to_string(),
                        to: new_state.as_str().to_string(),
                    });
                }
            }

            if let Some(ref new_name) = updates.name {
                if *new_name != existing.name {
                    let now = SqliteStorage::now_ms();
                    conn.execute(
                        "INSERT INTO entity_previous_names (entity_id, name, renamed_at) VALUES (?1, ?2, ?3)",
                        params![id, existing.name, now],
                    )?;
                }
            }

            let name = updates.name.unwrap_or(existing.name);
            let kind = updates.kind.unwrap_or(existing.kind);
            let parent_id = updates.parent_id.unwrap_or(existing.parent_id);
            let source = updates.source.unwrap_or(existing.source);
            let state = updates.state.unwrap_or(existing.state);
            let version_ns = updates.version_ns.unwrap_or(existing.version_ns);
            let file_path = updates.file_path.unwrap_or(existing.file_path);
            let intent = updates.intent.unwrap_or(existing.intent);
            let leading_comments = updates.leading_comments.unwrap_or(existing.leading_comments);
            let trailing_comments = updates.trailing_comments.unwrap_or(existing.trailing_comments);
            let now = SqliteStorage::now_ms();

            conn.execute(
                "UPDATE entities SET name = ?1, kind = ?2, parent_id = ?3, source = ?4,
                        state = ?5, version_ns = ?6, file_path = ?7, intent = ?8,
                        leading_comments = ?9, trailing_comments = ?10, modified_at = ?11
                 WHERE id = ?12",
                params![
                    name, kind.as_str(), parent_id, source, state.as_str(),
                    version_ns, file_path, intent, leading_comments, trailing_comments, now, id,
                ],
            )?;

            conn.query_row(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE id = ?1",
                params![id],
                row_to_entity,
            )
            .map_err(Into::into)
        })
    }

    async fn delete_entity(&self, id: &str) -> Result<bool> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<bool> {
            let rows = conn.execute("DELETE FROM entities WHERE id = ?1", params![id])?;
            Ok(rows > 0)
        })
    }

    async fn list_entities(
        &self,
        kind: Option<EntityKind>,
        state: Option<EntityState>,
        parent_id: Option<&str>,
    ) -> Result<Vec<Entity>> {
        let parent_id = parent_id.map(|s| s.to_string());
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<Entity>> {
            let mut sql = String::from(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE 1=1",
            );
            let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

            if let Some(k) = kind {
                param_values.push(Box::new(k.as_str().to_string()));
                sql.push_str(&format!(" AND kind = ?{}", param_values.len()));
            }
            if let Some(s) = state {
                param_values.push(Box::new(s.as_str().to_string()));
                sql.push_str(&format!(" AND state = ?{}", param_values.len()));
            }
            if let Some(p) = parent_id {
                param_values.push(Box::new(p));
                sql.push_str(&format!(" AND parent_id = ?{}", param_values.len()));
            }

            sql.push_str(" ORDER BY name");

            let params_refs: Vec<&dyn rusqlite::types::ToSql> =
                param_values.iter().map(|p| p.as_ref()).collect();

            let mut stmt = conn.prepare(&sql)?;
            let entities = stmt
                .query_map(params_refs.as_slice(), row_to_entity)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(entities)
        })
    }

    async fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>> {
        let file_path = file_path.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<Entity>> {
            let mut stmt = conn.prepare(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE file_path = ?1 ORDER BY name",
            )?;
            let entities = stmt
                .query_map(params![file_path], row_to_entity)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(entities)
        })
    }

    async fn get_entity_file_paths(&self) -> Result<Vec<String>> {
        call!(self.conn, |conn: &mut Connection| -> Result<Vec<String>> {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT file_path FROM entities WHERE file_path IS NOT NULL ORDER BY file_path",
            )?;
            let paths = stmt
                .query_map([], |row| row.get(0))?
                .collect::<std::result::Result<Vec<String>, _>>()?;
            Ok(paths)
        })
    }

    // ================================================================
    // Relationship CRUD
    // ================================================================

    async fn create_relationship(&self, rel: &Relationship) -> Result<()> {
        let rel = rel.clone();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            conn.execute(
                "INSERT INTO relationships (from_id, to_id, type, ordinal, metadata)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    rel.from_id, rel.to_id, rel.rel_type.as_str(), rel.ordinal,
                    rel.metadata.as_ref().map(|v| v.to_string()),
                ],
            )
            .map_err(|e| {
                if let rusqlite::Error::SqliteFailure(ref err, _) = e {
                    if err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY {
                        return AivcsError::DuplicateRelationship {
                            from_id: rel.from_id.clone(),
                            to_id: rel.to_id.clone(),
                            rel_type: rel.rel_type.as_str().to_string(),
                        };
                    }
                }
                AivcsError::Database(e)
            })?;
            Ok(())
        })
    }

    async fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>> {
        let from_id = from_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<Relationship>> {
            let mut stmt = conn.prepare(
                "SELECT from_id, to_id, type, ordinal, metadata
                 FROM relationships WHERE from_id = ?1 ORDER BY type, ordinal",
            )?;
            let rels = stmt
                .query_map(params![from_id], row_to_relationship)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rels)
        })
    }

    async fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>> {
        let to_id = to_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<Relationship>> {
            let mut stmt = conn.prepare(
                "SELECT from_id, to_id, type, ordinal, metadata
                 FROM relationships WHERE to_id = ?1 ORDER BY type, ordinal",
            )?;
            let rels = stmt
                .query_map(params![to_id], row_to_relationship)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rels)
        })
    }

    async fn delete_relationship(
        &self,
        from_id: &str,
        to_id: &str,
        rel_type: RelationshipType,
        ordinal: i32,
    ) -> Result<bool> {
        let from_id = from_id.to_string();
        let to_id = to_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<bool> {
            let rows = conn.execute(
                "DELETE FROM relationships WHERE from_id = ?1 AND to_id = ?2 AND type = ?3 AND ordinal = ?4",
                params![from_id, to_id, rel_type.as_str(), ordinal],
            )?;
            Ok(rows > 0)
        })
    }

    async fn delete_relationships_for(&self, entity_id: &str) -> Result<u64> {
        let entity_id = entity_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<u64> {
            let rows = conn.execute(
                "DELETE FROM relationships WHERE from_id = ?1 OR to_id = ?1",
                params![entity_id],
            )?;
            Ok(rows as u64)
        })
    }

    // ================================================================
    // TypeNode CRUD
    // ================================================================

    async fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode> {
        call!(self.conn, move |conn: &mut Connection| -> Result<TypeNode> {
            let now = SqliteStorage::now_ms();
            conn.execute(
                "INSERT INTO type_nodes (id, kind, language, defined_by, package, version, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![input.id, input.kind.as_str(), input.language, input.defined_by, input.package, input.version, now],
            )?;
            conn.query_row(
                "SELECT id, kind, language, defined_by, package, version, created_at
                 FROM type_nodes WHERE id = ?1",
                params![input.id],
                |row| {
                    Ok(TypeNode {
                        id: row.get(0)?,
                        kind: TypeKind::from_str(&row.get::<_, String>(1)?).unwrap_or(TypeKind::Primitive),
                        language: row.get(2)?,
                        defined_by: row.get(3)?,
                        package: row.get(4)?,
                        version: row.get(5)?,
                        created_at: row.get(6)?,
                    })
                },
            )
            .map_err(Into::into)
        })
    }

    async fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<TypeNode>> {
            conn.query_row(
                "SELECT id, kind, language, defined_by, package, version, created_at
                 FROM type_nodes WHERE id = ?1",
                params![id],
                |row| {
                    Ok(TypeNode {
                        id: row.get(0)?,
                        kind: TypeKind::from_str(&row.get::<_, String>(1)?).unwrap_or(TypeKind::Primitive),
                        language: row.get(2)?,
                        defined_by: row.get(3)?,
                        package: row.get(4)?,
                        version: row.get(5)?,
                        created_at: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
        })
    }

    async fn delete_type_node(&self, id: &str) -> Result<bool> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<bool> {
            let rows = conn.execute("DELETE FROM type_nodes WHERE id = ?1", params![id])?;
            Ok(rows > 0)
        })
    }

    // ================================================================
    // Chain CRUD
    // ================================================================

    async fn create_chain(&self, input: ChainInput) -> Result<Chain> {
        call!(self.conn, move |conn: &mut Connection| -> Result<Chain> {
            let id = SqliteStorage::new_id("ch");
            let now = SqliteStorage::now_ms();

            let v: String = conn.query_row(
                "SELECT value FROM storage_meta WHERE key = 'version'",
                [],
                |row| row.get(0),
            )?;
            let base_version = v.parse::<i64>().unwrap_or(0);

            let initial_phase = match input.chain_type {
                ChainType::Exploration | ChainType::Propagation => ChainPhase::Implement,
                ChainType::Transaction => ChainPhase::Define,
            };

            conn.execute(
                "INSERT INTO chains (id, type, name, phase, author, started_at, base_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, input.chain_type.as_str(), input.name, initial_phase.as_str(), input.author, now, base_version],
            )?;

            conn.query_row(
                "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                 FROM chains WHERE id = ?1",
                params![id],
                row_to_chain,
            )
            .map_err(Into::into)
        })
    }

    async fn get_chain(&self, id: &str) -> Result<Option<Chain>> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<Chain>> {
            conn.query_row(
                "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                 FROM chains WHERE id = ?1",
                params![id],
                row_to_chain,
            )
            .optional()
            .map_err(Into::into)
        })
    }

    async fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Chain> {
            let existing = conn
                .query_row(
                    "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                     FROM chains WHERE id = ?1",
                    params![id],
                    row_to_chain,
                )
                .optional()?
                .ok_or_else(|| AivcsError::ChainNotFound(id.clone()))?;

            if existing.phase.is_terminal() {
                return Err(AivcsError::ChainTerminal(id.clone()));
            }

            let committed_at = if phase == ChainPhase::Committed {
                Some(SqliteStorage::now_ms())
            } else {
                existing.committed_at
            };

            let committed_version = if phase == ChainPhase::Committed {
                let v: String = conn.query_row(
                    "SELECT value FROM storage_meta WHERE key = 'version'",
                    [],
                    |row| row.get(0),
                )?;
                let current = v.parse::<i64>().unwrap_or(0);
                let next = current + 1;
                conn.execute(
                    "UPDATE storage_meta SET value = ?1 WHERE key = 'version'",
                    params![next.to_string()],
                )?;
                Some(next)
            } else {
                existing.committed_version
            };

            conn.execute(
                "UPDATE chains SET phase = ?1, committed_at = ?2, committed_version = ?3 WHERE id = ?4",
                params![phase.as_str(), committed_at, committed_version, id],
            )?;

            conn.query_row(
                "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                 FROM chains WHERE id = ?1",
                params![id],
                row_to_chain,
            )
            .map_err(Into::into)
        })
    }

    async fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()> {
        let chain_id = chain_id.to_string();
        let adr_id = adr_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            conn.execute("UPDATE chains SET adr_id = ?1 WHERE id = ?2", params![adr_id, chain_id])?;
            Ok(())
        })
    }

    async fn list_chains(
        &self,
        chain_type: Option<ChainType>,
        phase: Option<ChainPhase>,
    ) -> Result<Vec<Chain>> {
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<Chain>> {
            let mut sql = String::from(
                "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                 FROM chains WHERE 1=1",
            );
            let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

            if let Some(ct) = chain_type {
                param_values.push(Box::new(ct.as_str().to_string()));
                sql.push_str(&format!(" AND type = ?{}", param_values.len()));
            }
            if let Some(p) = phase {
                param_values.push(Box::new(p.as_str().to_string()));
                sql.push_str(&format!(" AND phase = ?{}", param_values.len()));
            }

            sql.push_str(" ORDER BY started_at DESC");

            let params_refs: Vec<&dyn rusqlite::types::ToSql> =
                param_values.iter().map(|p| p.as_ref()).collect();

            let mut stmt = conn.prepare(&sql)?;
            let chains = stmt
                .query_map(params_refs.as_slice(), row_to_chain)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(chains)
        })
    }

    async fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()> {
        let chain_id = chain_id.to_string();
        let entity_id = entity_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            conn.execute(
                "INSERT OR IGNORE INTO chain_entities (chain_id, entity_id) VALUES (?1, ?2)",
                params![chain_id, entity_id],
            )?;
            Ok(())
        })
    }

    async fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>> {
        let chain_id = chain_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<String>> {
            let mut stmt = conn.prepare("SELECT entity_id FROM chain_entities WHERE chain_id = ?1")?;
            let ids = stmt
                .query_map(params![chain_id], |row| row.get(0))?
                .collect::<std::result::Result<Vec<String>, _>>()?;
            Ok(ids)
        })
    }

    // ================================================================
    // ADR CRUD
    // ================================================================

    async fn create_adr(&self, input: AdrInput) -> Result<Adr> {
        call!(self.conn, move |conn: &mut Connection| -> Result<Adr> {
            if input.adr_type == AdrType::Bugfix && input.root_cause.is_none() {
                return Err(AivcsError::MissingRootCause);
            }

            let id = SqliteStorage::new_id("adr");
            let now = SqliteStorage::now_ms();

            conn.execute(
                "INSERT INTO adrs (id, entity_id, chain_id, type, context, root_cause, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, input.entity_id, input.chain_id, input.adr_type.as_str(), input.context, input.root_cause, now],
            )?;

            for (i, criterion) in input.acceptance_criteria.iter().enumerate() {
                conn.execute(
                    "INSERT INTO adr_acceptance_criteria (adr_id, ordinal, criterion) VALUES (?1, ?2, ?3)",
                    params![id, i as i32, criterion],
                )?;
            }

            if let Some(alternatives) = &input.alternatives {
                for (i, alt) in alternatives.iter().enumerate() {
                    conn.execute(
                        "INSERT INTO adr_alternatives (adr_id, ordinal, option_text, rejected) VALUES (?1, ?2, ?3, ?4)",
                        params![id, i as i32, alt.option, alt.rejected],
                    )?;
                }
            }

            if let Some(consequences) = &input.consequences {
                for (i, consequence) in consequences.iter().enumerate() {
                    conn.execute(
                        "INSERT INTO adr_consequences (adr_id, ordinal, consequence) VALUES (?1, ?2, ?3)",
                        params![id, i as i32, consequence],
                    )?;
                }
            }

            get_adr_from_conn(conn, &id)?
                .ok_or_else(|| AivcsError::AdrNotFound(id))
        })
    }

    async fn get_adr(&self, id: &str) -> Result<Option<Adr>> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<Adr>> {
            get_adr_from_conn(conn, &id)
        })
    }

    async fn delete_adr(&self, id: &str) -> Result<bool> {
        let id = id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<bool> {
            let rows = conn.execute("DELETE FROM adrs WHERE id = ?1", params![id])?;
            Ok(rows > 0)
        })
    }

    // ================================================================
    // Test Proves CRUD
    // ================================================================

    async fn create_test_proves(&self, adr_id: &str, proves: &[(i32, String)]) -> Result<()> {
        let adr_id = adr_id.to_string();
        let proves = proves.to_vec();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            for (criterion_ordinal, prove_text) in &proves {
                conn.execute(
                    "INSERT INTO test_proves (adr_id, criterion_ordinal, prove_text)
                     VALUES (?1, ?2, ?3)",
                    params![adr_id, criterion_ordinal, prove_text],
                )?;
            }
            Ok(())
        })
    }

    async fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>> {
        let adr_id = adr_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<(i32, String)>> {
            let mut stmt = conn.prepare(
                "SELECT criterion_ordinal, prove_text FROM test_proves
                 WHERE adr_id = ?1 ORDER BY criterion_ordinal",
            )?;
            let proves = stmt
                .query_map(params![adr_id], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(proves)
        })
    }

    async fn delete_test_proves(&self, adr_id: &str) -> Result<u64> {
        let adr_id = adr_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<u64> {
            let rows = conn.execute("DELETE FROM test_proves WHERE adr_id = ?1", params![adr_id])?;
            Ok(rows as u64)
        })
    }

    // ================================================================
    // Entity Snapshot CRUD
    // ================================================================

    async fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot> {
        let entity = entity.clone();
        let chain_id = chain_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<EntitySnapshot> {
            let id = SqliteStorage::new_id("snap");
            let now = SqliteStorage::now_ms();

            conn.execute(
                "INSERT INTO entity_snapshots (id, entity_id, chain_id, name, kind, state, source, file_path, version_ns, intent, snapshot_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id, entity.id, chain_id, entity.name, entity.kind.as_str(),
                    entity.state.as_str(), entity.source, entity.file_path,
                    entity.version_ns, entity.intent, now,
                ],
            )?;

            Ok(EntitySnapshot {
                id,
                entity_id: entity.id,
                chain_id,
                name: entity.name,
                kind: entity.kind,
                state: entity.state,
                source: entity.source,
                file_path: entity.file_path,
                version_ns: entity.version_ns,
                intent: entity.intent,
                snapshot_at: now,
            })
        })
    }

    async fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>> {
        let entity_id = entity_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<EntitySnapshot>> {
            let mut stmt = conn.prepare(
                "SELECT id, entity_id, chain_id, name, kind, state, source, file_path, version_ns, intent, snapshot_at
                 FROM entity_snapshots WHERE entity_id = ?1 ORDER BY snapshot_at DESC",
            )?;
            let snaps = stmt
                .query_map(params![entity_id], |row| {
                    Ok(EntitySnapshot {
                        id: row.get(0)?,
                        entity_id: row.get(1)?,
                        chain_id: row.get(2)?,
                        name: row.get(3)?,
                        kind: EntityKind::from_str(&row.get::<_, String>(4)?).unwrap_or(EntityKind::Function),
                        state: EntityState::from_str(&row.get::<_, String>(5)?).unwrap_or(EntityState::Defined),
                        source: row.get(6)?,
                        file_path: row.get(7)?,
                        version_ns: row.get(8)?,
                        intent: row.get(9)?,
                        snapshot_at: row.get(10)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(snaps)
        })
    }

    // ================================================================
    // Embedding CRUD
    // ================================================================

    async fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()> {
        let entity_id = entity_id.to_string();
        let embedding = embedding.to_vec();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            let blob = floats_to_blob(&embedding);
            let now = SqliteStorage::now_ms();
            conn.execute(
                "INSERT INTO entity_embeddings (entity_id, embedding, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(entity_id) DO UPDATE SET embedding = ?2, updated_at = ?3",
                params![entity_id, blob, now],
            )?;
            Ok(())
        })
    }

    async fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>> {
        let entity_id = entity_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<Vec<f32>>> {
            conn.query_row(
                "SELECT embedding FROM entity_embeddings WHERE entity_id = ?1",
                params![entity_id],
                |row| {
                    let blob: Vec<u8> = row.get(0)?;
                    Ok(blob_to_floats(&blob))
                },
            )
            .optional()
            .map_err(Into::into)
        })
    }

    async fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>> {
        call!(self.conn, |conn: &mut Connection| -> Result<Vec<(String, Vec<f32>)>> {
            let mut stmt = conn.prepare("SELECT entity_id, embedding FROM entity_embeddings")?;
            let results = stmt
                .query_map([], |row| {
                    let id: String = row.get(0)?;
                    let blob: Vec<u8> = row.get(1)?;
                    Ok((id, blob_to_floats(&blob)))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(results)
        })
    }

    async fn delete_embedding(&self, entity_id: &str) -> Result<bool> {
        let entity_id = entity_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<bool> {
            let rows = conn.execute(
                "DELETE FROM entity_embeddings WHERE entity_id = ?1",
                params![entity_id],
            )?;
            Ok(rows > 0)
        })
    }

    async fn count_embeddings(&self) -> Result<usize> {
        call!(self.conn, |conn: &mut Connection| -> Result<usize> {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM entity_embeddings",
                [],
                |row| row.get(0),
            )?;
            Ok(count as usize)
        })
    }

    // ================================================================
    // File Snapshot CRUD
    // ================================================================

    async fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()> {
        let snapshot = snapshot.clone();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            conn.execute(
                "INSERT INTO file_snapshots (file_path, content, hash, preamble, state, generated, rendered_at, materialized_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(file_path) DO UPDATE SET
                    content = ?2, hash = ?3, preamble = ?4, state = ?5,
                    generated = ?6, rendered_at = ?7, materialized_at = ?8",
                params![
                    snapshot.file_path, snapshot.content, snapshot.hash, snapshot.preamble,
                    snapshot.state.as_str(), snapshot.generated as i32,
                    snapshot.rendered_at, snapshot.materialized_at,
                ],
            )?;
            Ok(())
        })
    }

    async fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>> {
        let file_path = file_path.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Option<FileSnapshot>> {
            conn.query_row(
                "SELECT file_path, content, hash, preamble, state, generated, rendered_at, materialized_at
                 FROM file_snapshots WHERE file_path = ?1",
                params![file_path],
                row_to_file_snapshot,
            )
            .optional()
            .map_err(Into::into)
        })
    }

    async fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>> {
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<FileSnapshot>> {
            let mut sql = String::from(
                "SELECT file_path, content, hash, preamble, state, generated, rendered_at, materialized_at
                 FROM file_snapshots",
            );
            let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

            if let Some(s) = state {
                param_values.push(Box::new(s.as_str().to_string()));
                sql.push_str(&format!(" WHERE state = ?{}", param_values.len()));
            }

            sql.push_str(" ORDER BY file_path");

            let params_refs: Vec<&dyn rusqlite::types::ToSql> =
                param_values.iter().map(|p| p.as_ref()).collect();

            let mut stmt = conn.prepare(&sql)?;
            let snapshots = stmt
                .query_map(params_refs.as_slice(), row_to_file_snapshot)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(snapshots)
        })
    }

    async fn update_file_snapshot_state(
        &self,
        file_path: &str,
        state: FileState,
        materialized_at: Option<i64>,
    ) -> Result<()> {
        let file_path = file_path.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            conn.execute(
                "UPDATE file_snapshots SET state = ?1, materialized_at = ?2 WHERE file_path = ?3",
                params![state.as_str(), materialized_at, file_path],
            )?;
            Ok(())
        })
    }

    async fn delete_file_snapshot(&self, file_path: &str) -> Result<bool> {
        let file_path = file_path.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<bool> {
            let rows = conn.execute(
                "DELETE FROM file_snapshots WHERE file_path = ?1",
                params![file_path],
            )?;
            Ok(rows > 0)
        })
    }

    // ================================================================
    // Conflict Detection
    // ================================================================

    async fn detect_version_conflicts(&self, chain_id: &str, base_version: i64) -> Result<Vec<String>> {
        let chain_id = chain_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<String>> {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT ce.entity_id FROM chains c
                 JOIN chain_entities ce ON ce.chain_id = c.id
                 WHERE c.phase = 'COMMITTED'
                   AND c.committed_version > ?1
                   AND ce.entity_id IN (SELECT entity_id FROM chain_entities WHERE chain_id = ?2)",
            )?;
            let ids = stmt
                .query_map(params![base_version, chain_id], |row| row.get(0))?
                .collect::<std::result::Result<Vec<String>, _>>()?;
            Ok(ids)
        })
    }

    async fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>> {
        let chain_id = chain_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<Vec<String>> {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT ce.entity_id FROM chains c
                 JOIN chain_entities ce ON ce.chain_id = c.id
                 WHERE c.id != ?1
                   AND c.phase IN ('DEFINE', 'SPECIFY', 'IMPLEMENT', 'BLOCKED')
                   AND ce.entity_id IN (SELECT entity_id FROM chain_entities WHERE chain_id = ?1)",
            )?;
            let ids = stmt
                .query_map(params![chain_id], |row| row.get(0))?
                .collect::<std::result::Result<Vec<String>, _>>()?;
            Ok(ids)
        })
    }

    async fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()> {
        let chain_id = chain_id.to_string();
        call!(self.conn, move |conn: &mut Connection| -> Result<()> {
            conn.execute(
                "UPDATE chains SET base_version = ?1 WHERE id = ?2",
                params![new_base, chain_id],
            )?;
            Ok(())
        })
    }
}

// ================================================================
// Row mapping helper functions (used inside conn.call closures)
// ================================================================

fn row_to_entity(row: &rusqlite::Row) -> rusqlite::Result<Entity> {
    Ok(Entity {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: EntityKind::from_str(&row.get::<_, String>(2)?).unwrap_or(EntityKind::Function),
        parent_id: row.get(3)?,
        source: row.get(4)?,
        state: EntityState::from_str(&row.get::<_, String>(5)?).unwrap_or(EntityState::Defined),
        version_ns: row.get(6)?,
        file_path: row.get(7)?,
        intent: row.get(8)?,
        leading_comments: row.get(9)?,
        trailing_comments: row.get(10)?,
        created_at: row.get(11)?,
        modified_at: row.get(12)?,
    })
}

fn row_to_relationship(row: &rusqlite::Row) -> rusqlite::Result<Relationship> {
    let metadata_str: Option<String> = row.get(4)?;
    let metadata = metadata_str.and_then(|s| serde_json::from_str(&s).ok());
    Ok(Relationship {
        from_id: row.get(0)?,
        to_id: row.get(1)?,
        rel_type: RelationshipType::from_str(&row.get::<_, String>(2)?)
            .unwrap_or(RelationshipType::Calls),
        ordinal: row.get(3)?,
        metadata,
    })
}

fn row_to_chain(row: &rusqlite::Row) -> rusqlite::Result<Chain> {
    Ok(Chain {
        id: row.get(0)?,
        chain_type: ChainType::from_str(&row.get::<_, String>(1)?)
            .unwrap_or(ChainType::Transaction),
        name: row.get(2)?,
        phase: ChainPhase::from_str(&row.get::<_, String>(3)?)
            .unwrap_or(ChainPhase::Define),
        author: row.get(4)?,
        adr_id: row.get(5)?,
        started_at: row.get(6)?,
        committed_at: row.get(7)?,
        base_version: row.get(8)?,
        committed_version: row.get(9)?,
    })
}

fn row_to_file_snapshot(row: &rusqlite::Row) -> rusqlite::Result<FileSnapshot> {
    Ok(FileSnapshot {
        file_path: row.get(0)?,
        content: row.get(1)?,
        hash: row.get(2)?,
        preamble: row.get(3)?,
        state: FileState::from_str(&row.get::<_, String>(4)?)
            .unwrap_or(FileState::Missing),
        generated: row.get::<_, i32>(5)? != 0,
        rendered_at: row.get(6)?,
        materialized_at: row.get(7)?,
    })
}

/// Get ADR with all child rows from a connection (used inside conn.call closures)
fn get_adr_from_conn(conn: &Connection, id: &str) -> Result<Option<Adr>> {
    let base = conn
        .query_row(
            "SELECT id, entity_id, chain_id, type, context, root_cause, created_at
             FROM adrs WHERE id = ?1",
            params![id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()?;

    let Some((id, entity_id, chain_id, adr_type, context, root_cause, created_at)) = base else {
        return Ok(None);
    };

    let mut stmt = conn.prepare(
        "SELECT criterion FROM adr_acceptance_criteria WHERE adr_id = ?1 ORDER BY ordinal",
    )?;
    let criteria = stmt
        .query_map(params![id], |row| row.get(0))?
        .collect::<std::result::Result<Vec<String>, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT option_text, rejected FROM adr_alternatives WHERE adr_id = ?1 ORDER BY ordinal",
    )?;
    let alternatives: Vec<Alternative> = stmt
        .query_map(params![id], |row| {
            Ok(Alternative {
                option: row.get(0)?,
                rejected: row.get(1)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT consequence FROM adr_consequences WHERE adr_id = ?1 ORDER BY ordinal",
    )?;
    let consequences: Vec<String> = stmt
        .query_map(params![id], |row| row.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    Ok(Some(Adr {
        id,
        entity_id,
        chain_id,
        acceptance_criteria: criteria,
        adr_type: AdrType::from_str(&adr_type).unwrap_or(AdrType::Feature),
        context,
        alternatives: if alternatives.is_empty() { None } else { Some(alternatives) },
        consequences: if consequences.is_empty() { None } else { Some(consequences) },
        root_cause,
        created_at,
    }))
}

// ================================================================
// Embedding serialization helpers
// ================================================================

fn floats_to_blob(floats: &[f32]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(floats.len() * 4);
    for f in floats {
        blob.extend_from_slice(&f.to_le_bytes());
    }
    blob
}

fn blob_to_floats(blob: &[u8]) -> Vec<f32> {
    blob.chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}
