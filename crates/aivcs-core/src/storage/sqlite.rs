use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::storage::migrations;
use crate::storage::Storage;

/// SQLite-backed storage for AI-VCS.
pub struct SqliteStorage {
    conn: Connection,
}

impl SqliteStorage {
    /// Open (or create) a database at the given path.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::configure_and_migrate(conn)
    }

    /// Create an in-memory database (for tests).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::configure_and_migrate(conn)
    }

    fn configure_and_migrate(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        migrations::run_migrations(&conn)?;
        Ok(Self { conn })
    }

    /// Get raw connection reference (for transactions).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    fn now_ms() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    fn new_id(prefix: &str) -> String {
        format!("{}_{}", prefix, ulid::Ulid::new())
    }

    // ================================================================
    // Storage Meta
    // ================================================================

    pub fn get_version(&self) -> Result<i64> {
        let v: String = self.conn.query_row(
            "SELECT value FROM storage_meta WHERE key = 'version'",
            [],
            |row| row.get(0),
        )?;
        Ok(v.parse::<i64>().unwrap_or(0))
    }

    pub fn increment_version(&self) -> Result<i64> {
        let current = self.get_version()?;
        let next = current + 1;
        self.conn.execute(
            "UPDATE storage_meta SET value = ?1 WHERE key = 'version'",
            params![next.to_string()],
        )?;
        Ok(next)
    }

    // ================================================================
    // Entity CRUD
    // ================================================================

    pub fn create_entity(&self, input: EntityInput) -> Result<Entity> {
        // Check name uniqueness (SQLite UNIQUE constraint handles versioned,
        // but we need to enforce single-NULL uniqueness for version_ns)
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM entities WHERE name = ?1 AND version_ns IS ?2)",
            params![input.name, input.version_ns],
            |row| row.get(0),
        )?;
        if exists {
            return Err(AivcsError::DuplicateEntityName(input.name));
        }

        let id = Self::new_id("ent");
        let now = Self::now_ms();

        self.conn.execute(
            "INSERT INTO entities (id, name, kind, parent_id, source, state, version_ns, file_path, intent, created_at, modified_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'DEFINED', ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                input.name,
                input.kind.as_str(),
                input.parent_id,
                input.source,
                input.version_ns,
                input.file_path,
                input.intent,
                now,
                now,
            ],
        )?;

        self.get_entity(&id)?
            .ok_or_else(|| AivcsError::EntityNotFound(id))
    }

    pub fn get_entity(&self, id: &str) -> Result<Option<Entity>> {
        self.conn
            .query_row(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE id = ?1",
                params![id],
                |row| {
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
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>> {
        self.conn
            .query_row(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE name = ?1 AND version_ns IS ?2",
                params![name, version_ns],
                |row| {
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
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity> {
        let existing = self
            .get_entity(id)?
            .ok_or_else(|| AivcsError::EntityNotFound(id.to_string()))?;

        // Validate state transition if requested (no-op transitions are always allowed)
        if let Some(new_state) = updates.state {
            if new_state != existing.state && !existing.state.can_transition_to(new_state) {
                return Err(AivcsError::InvalidEntityTransition {
                    from: existing.state.as_str().to_string(),
                    to: new_state.as_str().to_string(),
                });
            }
        }

        // Track rename
        if let Some(ref new_name) = updates.name {
            if *new_name != existing.name {
                let now = Self::now_ms();
                self.conn.execute(
                    "INSERT INTO entity_previous_names (entity_id, name, renamed_at) VALUES (?1, ?2, ?3)",
                    params![id, existing.name, now],
                )?;
            }
        }

        // Build dynamic UPDATE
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
        let now = Self::now_ms();

        self.conn.execute(
            "UPDATE entities SET name = ?1, kind = ?2, parent_id = ?3, source = ?4,
                    state = ?5, version_ns = ?6, file_path = ?7, intent = ?8,
                    leading_comments = ?9, trailing_comments = ?10, modified_at = ?11
             WHERE id = ?12",
            params![
                name,
                kind.as_str(),
                parent_id,
                source,
                state.as_str(),
                version_ns,
                file_path,
                intent,
                leading_comments,
                trailing_comments,
                now,
                id,
            ],
        )?;

        self.get_entity(id)?
            .ok_or_else(|| AivcsError::EntityNotFound(id.to_string()))
    }

    pub fn delete_entity(&self, id: &str) -> Result<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM entities WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    pub fn list_entities(
        &self,
        kind: Option<EntityKind>,
        state: Option<EntityState>,
        parent_id: Option<&str>,
    ) -> Result<Vec<Entity>> {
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
            param_values.push(Box::new(p.to_string()));
            sql.push_str(&format!(" AND parent_id = ?{}", param_values.len()));
        }

        sql.push_str(" ORDER BY name");

        let params_refs: Vec<&dyn rusqlite::types::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();

        let mut stmt = self.conn.prepare(&sql)?;
        let entities = stmt
            .query_map(params_refs.as_slice(), |row| {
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
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(entities)
    }

    // ================================================================
    // Relationship CRUD
    // ================================================================

    pub fn create_relationship(&self, rel: &Relationship) -> Result<()> {
        self.conn.execute(
            "INSERT INTO relationships (from_id, to_id, type, ordinal, metadata)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                rel.from_id,
                rel.to_id,
                rel.rel_type.as_str(),
                rel.ordinal,
                rel.metadata.as_ref().map(|v| v.to_string()),
            ],
        ).map_err(|e| {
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
    }

    pub fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>> {
        let mut stmt = self.conn.prepare(
            "SELECT from_id, to_id, type, ordinal, metadata
             FROM relationships WHERE from_id = ?1 ORDER BY type, ordinal",
        )?;
        let rels = stmt
            .query_map(params![from_id], Self::row_to_relationship)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rels)
    }

    pub fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>> {
        let mut stmt = self.conn.prepare(
            "SELECT from_id, to_id, type, ordinal, metadata
             FROM relationships WHERE to_id = ?1 ORDER BY type, ordinal",
        )?;
        let rels = stmt
            .query_map(params![to_id], Self::row_to_relationship)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rels)
    }

    pub fn delete_relationship(
        &self,
        from_id: &str,
        to_id: &str,
        rel_type: RelationshipType,
        ordinal: i32,
    ) -> Result<bool> {
        let rows = self.conn.execute(
            "DELETE FROM relationships WHERE from_id = ?1 AND to_id = ?2 AND type = ?3 AND ordinal = ?4",
            params![from_id, to_id, rel_type.as_str(), ordinal],
        )?;
        Ok(rows > 0)
    }

    pub fn delete_relationships_for(&self, entity_id: &str) -> Result<u64> {
        let rows = self.conn.execute(
            "DELETE FROM relationships WHERE from_id = ?1 OR to_id = ?1",
            params![entity_id],
        )?;
        Ok(rows as u64)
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

    // ================================================================
    // TypeNode CRUD
    // ================================================================

    pub fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode> {
        let now = Self::now_ms();
        self.conn.execute(
            "INSERT INTO type_nodes (id, kind, language, defined_by, package, version, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                input.id,
                input.kind.as_str(),
                input.language,
                input.defined_by,
                input.package,
                input.version,
                now,
            ],
        )?;
        self.get_type_node(&input.id)?
            .ok_or_else(|| AivcsError::TypeNotFound(input.id))
    }

    pub fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>> {
        self.conn
            .query_row(
                "SELECT id, kind, language, defined_by, package, version, created_at
                 FROM type_nodes WHERE id = ?1",
                params![id],
                |row| {
                    Ok(TypeNode {
                        id: row.get(0)?,
                        kind: TypeKind::from_str(&row.get::<_, String>(1)?)
                            .unwrap_or(TypeKind::Primitive),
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
    }

    pub fn delete_type_node(&self, id: &str) -> Result<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM type_nodes WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    // ================================================================
    // Chain CRUD
    // ================================================================

    pub fn create_chain(&self, input: ChainInput) -> Result<Chain> {
        let id = Self::new_id("ch");
        let now = Self::now_ms();
        let base_version = self.get_version()?;

        // Exploration chains start in IMPLEMENT phase (no ADR/test ceremony)
        let initial_phase = match input.chain_type {
            ChainType::Exploration | ChainType::Propagation => ChainPhase::Implement,
            ChainType::Transaction => ChainPhase::Define,
        };

        self.conn.execute(
            "INSERT INTO chains (id, type, name, phase, author, started_at, base_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                input.chain_type.as_str(),
                input.name,
                initial_phase.as_str(),
                input.author,
                now,
                base_version,
            ],
        )?;

        self.get_chain(&id)?
            .ok_or_else(|| AivcsError::ChainNotFound(id))
    }

    pub fn get_chain(&self, id: &str) -> Result<Option<Chain>> {
        self.conn
            .query_row(
                "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                 FROM chains WHERE id = ?1",
                params![id],
                Self::row_to_chain,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain> {
        let existing = self
            .get_chain(id)?
            .ok_or_else(|| AivcsError::ChainNotFound(id.to_string()))?;

        if existing.phase.is_terminal() {
            return Err(AivcsError::ChainTerminal(id.to_string()));
        }

        let committed_at = if phase == ChainPhase::Committed {
            Some(Self::now_ms())
        } else {
            existing.committed_at
        };

        let committed_version = if phase == ChainPhase::Committed {
            Some(self.increment_version()?)
        } else {
            existing.committed_version
        };

        self.conn.execute(
            "UPDATE chains SET phase = ?1, committed_at = ?2, committed_version = ?3 WHERE id = ?4",
            params![phase.as_str(), committed_at, committed_version, id],
        )?;

        self.get_chain(id)?
            .ok_or_else(|| AivcsError::ChainNotFound(id.to_string()))
    }

    pub fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE chains SET adr_id = ?1 WHERE id = ?2",
            params![adr_id, chain_id],
        )?;
        Ok(())
    }

    pub fn list_chains(
        &self,
        chain_type: Option<ChainType>,
        phase: Option<ChainPhase>,
    ) -> Result<Vec<Chain>> {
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

        let mut stmt = self.conn.prepare(&sql)?;
        let chains = stmt
            .query_map(params_refs.as_slice(), Self::row_to_chain)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(chains)
    }

    /// Add an entity to a chain's tracked set.
    pub fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO chain_entities (chain_id, entity_id) VALUES (?1, ?2)",
            params![chain_id, entity_id],
        )?;
        Ok(())
    }

    /// Get all entity IDs tracked by a chain.
    pub fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT entity_id FROM chain_entities WHERE chain_id = ?1")?;
        let ids = stmt
            .query_map(params![chain_id], |row| row.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(ids)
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

    // ================================================================
    // ADR CRUD
    // ================================================================

    pub fn create_adr(&self, input: AdrInput) -> Result<Adr> {
        // Validate bugfix requires root_cause
        if input.adr_type == AdrType::Bugfix && input.root_cause.is_none() {
            return Err(AivcsError::MissingRootCause);
        }

        let id = Self::new_id("adr");
        let now = Self::now_ms();

        self.conn.execute(
            "INSERT INTO adrs (id, entity_id, chain_id, type, context, root_cause, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                input.entity_id,
                input.chain_id,
                input.adr_type.as_str(),
                input.context,
                input.root_cause,
                now,
            ],
        )?;

        // Insert acceptance criteria
        for (i, criterion) in input.acceptance_criteria.iter().enumerate() {
            self.conn.execute(
                "INSERT INTO adr_acceptance_criteria (adr_id, ordinal, criterion) VALUES (?1, ?2, ?3)",
                params![id, i as i32, criterion],
            )?;
        }

        // Insert alternatives
        if let Some(alternatives) = &input.alternatives {
            for (i, alt) in alternatives.iter().enumerate() {
                self.conn.execute(
                    "INSERT INTO adr_alternatives (adr_id, ordinal, option_text, rejected) VALUES (?1, ?2, ?3, ?4)",
                    params![id, i as i32, alt.option, alt.rejected],
                )?;
            }
        }

        // Insert consequences
        if let Some(consequences) = &input.consequences {
            for (i, consequence) in consequences.iter().enumerate() {
                self.conn.execute(
                    "INSERT INTO adr_consequences (adr_id, ordinal, consequence) VALUES (?1, ?2, ?3)",
                    params![id, i as i32, consequence],
                )?;
            }
        }

        self.get_adr(&id)?
            .ok_or_else(|| AivcsError::AdrNotFound(id))
    }

    pub fn get_adr(&self, id: &str) -> Result<Option<Adr>> {
        let base = self
            .conn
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

        let Some((id, entity_id, chain_id, adr_type, context, root_cause, created_at)) = base
        else {
            return Ok(None);
        };

        // Load acceptance criteria
        let mut stmt = self.conn.prepare(
            "SELECT criterion FROM adr_acceptance_criteria WHERE adr_id = ?1 ORDER BY ordinal",
        )?;
        let criteria = stmt
            .query_map(params![id], |row| row.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;

        // Load alternatives
        let mut stmt = self.conn.prepare(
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

        // Load consequences
        let mut stmt = self.conn.prepare(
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
            alternatives: if alternatives.is_empty() {
                None
            } else {
                Some(alternatives)
            },
            consequences: if consequences.is_empty() {
                None
            } else {
                Some(consequences)
            },
            root_cause,
            created_at,
        }))
    }

    // ================================================================
    // Entity Snapshot CRUD
    // ================================================================

    pub fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot> {
        let id = Self::new_id("snap");
        let now = Self::now_ms();

        self.conn.execute(
            "INSERT INTO entity_snapshots (id, entity_id, chain_id, name, kind, state, source, file_path, version_ns, intent, snapshot_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                entity.id,
                chain_id,
                entity.name,
                entity.kind.as_str(),
                entity.state.as_str(),
                entity.source,
                entity.file_path,
                entity.version_ns,
                entity.intent,
                now,
            ],
        )?;

        Ok(EntitySnapshot {
            id,
            entity_id: entity.id.clone(),
            chain_id: chain_id.to_string(),
            name: entity.name.clone(),
            kind: entity.kind,
            state: entity.state,
            source: entity.source.clone(),
            file_path: entity.file_path.clone(),
            version_ns: entity.version_ns.clone(),
            intent: entity.intent.clone(),
            snapshot_at: now,
        })
    }

    // ================================================================
    // Test Proves CRUD
    // ================================================================

    pub fn create_test_proves(
        &self,
        adr_id: &str,
        proves: &[(i32, &str)],
    ) -> Result<()> {
        for (criterion_ordinal, prove_text) in proves {
            self.conn.execute(
                "INSERT INTO test_proves (adr_id, criterion_ordinal, prove_text)
                 VALUES (?1, ?2, ?3)",
                params![adr_id, criterion_ordinal, prove_text],
            )?;
        }
        Ok(())
    }

    pub fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT criterion_ordinal, prove_text FROM test_proves
             WHERE adr_id = ?1 ORDER BY criterion_ordinal",
        )?;
        let proves = stmt
            .query_map(params![adr_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(proves)
    }

    pub fn delete_test_proves(&self, adr_id: &str) -> Result<u64> {
        let rows = self
            .conn
            .execute("DELETE FROM test_proves WHERE adr_id = ?1", params![adr_id])?;
        Ok(rows as u64)
    }

    // ================================================================
    // Conflict Detection
    // ================================================================

    /// Check 1: Has any chain committed changes to overlapping entities since our base_version?
    pub fn detect_version_conflicts(
        &self,
        chain_id: &str,
        base_version: i64,
    ) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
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
    }

    /// Check 2: Is another in-flight chain touching our entities?
    pub fn detect_active_conflicts(
        &self,
        chain_id: &str,
    ) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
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
    }

    /// Update a chain's base_version (for rebase after conflict resolution).
    pub fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE chains SET base_version = ?1 WHERE id = ?2",
            params![new_base, chain_id],
        )?;
        Ok(())
    }

    /// Delete an ADR and all its child rows (cascading).
    pub fn delete_adr(&self, id: &str) -> Result<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM adrs WHERE id = ?1", params![id])?;
        Ok(rows > 0)
    }

    // ================================================================
    // Entity Snapshot CRUD
    // ================================================================

    pub fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>> {
        let mut stmt = self.conn.prepare(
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
    }

    // ================================================================
    // Embedding CRUD
    // ================================================================

    /// Store or update an embedding for an entity.
    pub fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()> {
        let blob = floats_to_blob(embedding);
        let now = Self::now_ms();
        self.conn.execute(
            "INSERT INTO entity_embeddings (entity_id, embedding, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(entity_id) DO UPDATE SET embedding = ?2, updated_at = ?3",
            params![entity_id, blob, now],
        )?;
        Ok(())
    }

    /// Get the embedding for an entity.
    pub fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>> {
        self.conn
            .query_row(
                "SELECT embedding FROM entity_embeddings WHERE entity_id = ?1",
                params![entity_id],
                |row| {
                    let blob: Vec<u8> = row.get(0)?;
                    Ok(blob_to_floats(&blob))
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// Get all embeddings (for brute-force search).
    /// Returns (entity_id, embedding) pairs.
    pub fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT entity_id, embedding FROM entity_embeddings",
        )?;
        let results = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let blob: Vec<u8> = row.get(1)?;
                Ok((id, blob_to_floats(&blob)))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(results)
    }

    /// Delete an entity's embedding.
    pub fn delete_embedding(&self, entity_id: &str) -> Result<bool> {
        let rows = self.conn.execute(
            "DELETE FROM entity_embeddings WHERE entity_id = ?1",
            params![entity_id],
        )?;
        Ok(rows > 0)
    }

    /// Count total embeddings stored.
    pub fn count_embeddings(&self) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM entity_embeddings",
            [],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    // ================================================================
    // File Snapshot CRUD
    // ================================================================

    pub fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()> {
        self.conn.execute(
            "INSERT INTO file_snapshots (file_path, content, hash, preamble, state, generated, rendered_at, materialized_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(file_path) DO UPDATE SET
                content = ?2, hash = ?3, preamble = ?4, state = ?5,
                generated = ?6, rendered_at = ?7, materialized_at = ?8",
            params![
                snapshot.file_path,
                snapshot.content,
                snapshot.hash,
                snapshot.preamble,
                snapshot.state.as_str(),
                snapshot.generated as i32,
                snapshot.rendered_at,
                snapshot.materialized_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>> {
        self.conn
            .query_row(
                "SELECT file_path, content, hash, preamble, state, generated, rendered_at, materialized_at
                 FROM file_snapshots WHERE file_path = ?1",
                params![file_path],
                |row| {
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
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>> {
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

        let mut stmt = self.conn.prepare(&sql)?;
        let snapshots = stmt
            .query_map(params_refs.as_slice(), |row| {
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
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(snapshots)
    }

    pub fn update_file_snapshot_state(
        &self,
        file_path: &str,
        state: FileState,
        materialized_at: Option<i64>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE file_snapshots SET state = ?1, materialized_at = ?2 WHERE file_path = ?3",
            params![state.as_str(), materialized_at, file_path],
        )?;
        Ok(())
    }

    pub fn delete_file_snapshot(&self, file_path: &str) -> Result<bool> {
        let rows = self.conn.execute(
            "DELETE FROM file_snapshots WHERE file_path = ?1",
            params![file_path],
        )?;
        Ok(rows > 0)
    }

    /// Get all entities that belong to a file path.
    pub fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                    intent, leading_comments, trailing_comments, created_at, modified_at
             FROM entities WHERE file_path = ?1 ORDER BY name",
        )?;
        let entities = stmt
            .query_map(params![file_path], |row| {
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
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(entities)
    }

    /// Get all unique file paths that have entities.
    pub fn get_entity_file_paths(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT file_path FROM entities WHERE file_path IS NOT NULL ORDER BY file_path",
        )?;
        let paths = stmt
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(paths)
    }
}

// ================================================================
// Storage trait implementation
// ================================================================

impl Storage for SqliteStorage {
    fn get_version(&self) -> Result<i64> { self.get_version() }
    fn increment_version(&self) -> Result<i64> { self.increment_version() }

    fn create_entity(&self, input: EntityInput) -> Result<Entity> { self.create_entity(input) }
    fn get_entity(&self, id: &str) -> Result<Option<Entity>> { self.get_entity(id) }
    fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>> { self.get_entity_by_name(name, version_ns) }
    fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity> { self.update_entity(id, updates) }
    fn delete_entity(&self, id: &str) -> Result<bool> { self.delete_entity(id) }
    fn list_entities(&self, kind: Option<EntityKind>, state: Option<EntityState>, parent_id: Option<&str>) -> Result<Vec<Entity>> { self.list_entities(kind, state, parent_id) }
    fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>> { self.get_entities_for_file(file_path) }
    fn get_entity_file_paths(&self) -> Result<Vec<String>> { self.get_entity_file_paths() }

    fn create_relationship(&self, rel: &Relationship) -> Result<()> { self.create_relationship(rel) }
    fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>> { self.get_relationships_from(from_id) }
    fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>> { self.get_relationships_to(to_id) }
    fn delete_relationship(&self, from_id: &str, to_id: &str, rel_type: RelationshipType, ordinal: i32) -> Result<bool> { self.delete_relationship(from_id, to_id, rel_type, ordinal) }
    fn delete_relationships_for(&self, entity_id: &str) -> Result<u64> { self.delete_relationships_for(entity_id) }

    fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode> { self.create_type_node(input) }
    fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>> { self.get_type_node(id) }
    fn delete_type_node(&self, id: &str) -> Result<bool> { self.delete_type_node(id) }

    fn create_chain(&self, input: ChainInput) -> Result<Chain> { self.create_chain(input) }
    fn get_chain(&self, id: &str) -> Result<Option<Chain>> { self.get_chain(id) }
    fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain> { self.update_chain_phase(id, phase) }
    fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()> { self.set_chain_adr(chain_id, adr_id) }
    fn list_chains(&self, chain_type: Option<ChainType>, phase: Option<ChainPhase>) -> Result<Vec<Chain>> { self.list_chains(chain_type, phase) }
    fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()> { self.add_chain_entity(chain_id, entity_id) }
    fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>> { self.get_chain_entities(chain_id) }

    fn create_adr(&self, input: AdrInput) -> Result<Adr> { self.create_adr(input) }
    fn get_adr(&self, id: &str) -> Result<Option<Adr>> { self.get_adr(id) }
    fn delete_adr(&self, id: &str) -> Result<bool> { self.delete_adr(id) }

    fn create_test_proves(&self, adr_id: &str, proves: &[(i32, &str)]) -> Result<()> { self.create_test_proves(adr_id, proves) }
    fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>> { self.get_test_proves(adr_id) }
    fn delete_test_proves(&self, adr_id: &str) -> Result<u64> { self.delete_test_proves(adr_id) }

    fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot> { self.create_entity_snapshot(entity, chain_id) }
    fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>> { self.get_entity_snapshots(entity_id) }

    fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()> { self.upsert_embedding(entity_id, embedding) }
    fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>> { self.get_embedding(entity_id) }
    fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>> { self.get_all_embeddings() }
    fn delete_embedding(&self, entity_id: &str) -> Result<bool> { self.delete_embedding(entity_id) }
    fn count_embeddings(&self) -> Result<usize> { self.count_embeddings() }

    fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()> { self.upsert_file_snapshot(snapshot) }
    fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>> { self.get_file_snapshot(file_path) }
    fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>> { self.list_file_snapshots(state) }
    fn update_file_snapshot_state(&self, file_path: &str, state: FileState, materialized_at: Option<i64>) -> Result<()> { self.update_file_snapshot_state(file_path, state, materialized_at) }
    fn delete_file_snapshot(&self, file_path: &str) -> Result<bool> { self.delete_file_snapshot(file_path) }

    fn detect_version_conflicts(&self, chain_id: &str, base_version: i64) -> Result<Vec<String>> { self.detect_version_conflicts(chain_id, base_version) }
    fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>> { self.detect_active_conflicts(chain_id) }
    fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()> { self.update_chain_base_version(chain_id, new_base) }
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
