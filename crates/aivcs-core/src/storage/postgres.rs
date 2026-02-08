//! PostgreSQL storage backend for AI-VCS.
//!
//! Uses `deadpool-postgres` connection pooling with the async `tokio-postgres` crate.
//! All tables live in the `aivcs` schema (configurable).
//! Embeddings use pgvector's `vector(384)` type with HNSW indexing.

#![cfg(feature = "postgresql")]

use deadpool_postgres::{Config, Pool, Runtime};
use tokio_postgres::NoTls;

use async_trait::async_trait;
use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::storage::pg_migrations;
use crate::storage::Storage;

/// PostgreSQL-backed storage for AI-VCS.
pub struct PostgresStorage {
    pool: Pool,
    schema: String,
}

impl PostgresStorage {
    /// Connect to a PostgreSQL database and run migrations.
    ///
    /// `connection_string` is a libpq-compatible connection string, e.g.:
    /// - `"postgresql:///bobiverse_memory"`
    /// - `"host=localhost dbname=bobiverse_memory user=josh"`
    ///
    /// Creates the `aivcs` schema if it doesn't exist and runs pending migrations.
    pub async fn connect(connection_string: &str) -> Result<Self> {
        Self::connect_with_schema(connection_string, "aivcs").await
    }

    /// Connect with a custom schema name (useful for testing).
    pub async fn connect_with_schema(connection_string: &str, schema: &str) -> Result<Self> {
        let mut cfg = Config::new();
        cfg.url = Some(connection_string.to_string());

        let pool = cfg
            .create_pool(Some(Runtime::Tokio1), NoTls)
            .map_err(|e| AivcsError::PostgresDatabase(format!("pool creation failed: {}", e)))?;

        // Run migrations
        let mut client = pool
            .get()
            .await
            .map_err(|e| AivcsError::PostgresDatabase(format!("connection failed: {}", e)))?;
        pg_migrations::run_pg_migrations(&mut client, schema).await?;

        Ok(Self {
            pool,
            schema: schema.to_string(),
        })
    }

    /// Get a connection from the pool with search_path set.
    async fn conn(&self) -> Result<deadpool_postgres::Client> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| AivcsError::PostgresDatabase(format!("pool error: {}", e)))?;
        client
            .execute(
                &format!("SET search_path TO {}, public", self.schema),
                &[],
            )
            .await
            .map_err(pg_err)?;
        Ok(client)
    }

    fn now_ms() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    fn new_id(prefix: &str) -> String {
        format!("{}_{}", prefix, ulid::Ulid::new())
    }
}

#[async_trait]
impl Storage for PostgresStorage {
    // ================================================================
    // Storage Meta
    // ================================================================

    async fn get_version(&self) -> Result<i64> {
        let client = self.conn().await?;
        let row = client
            .query_one(
                "SELECT value FROM storage_meta WHERE key = 'version'",
                &[],
            )
            .await
            .map_err(pg_err)?;
        let v: String = row.get(0);
        Ok(v.parse::<i64>().unwrap_or(0))
    }

    async fn increment_version(&self) -> Result<i64> {
        let current = self.get_version().await?;
        let next = current + 1;
        let client = self.conn().await?;
        client
            .execute(
                "UPDATE storage_meta SET value = $1 WHERE key = 'version'",
                &[&next.to_string()],
            )
            .await
            .map_err(pg_err)?;
        Ok(next)
    }

    // ================================================================
    // Entity CRUD
    // ================================================================

    async fn create_entity(&self, input: EntityInput) -> Result<Entity> {
        let client = self.conn().await?;

        // Check name uniqueness
        let row = client
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM entities WHERE name = $1 AND version_ns IS NOT DISTINCT FROM $2)",
                &[&input.name, &input.version_ns],
            )
            .await
            .map_err(pg_err)?;
        let exists: bool = row.get(0);
        if exists {
            return Err(AivcsError::DuplicateEntityName(input.name));
        }

        let id = Self::new_id("ent");
        let now = Self::now_ms();
        let kind_str = input.kind.as_str().to_string();

        client
            .execute(
                "INSERT INTO entities (id, name, kind, parent_id, source, state, version_ns, file_path, intent, created_at, modified_at)
                 VALUES ($1, $2, $3, $4, $5, 'DEFINED', $6, $7, $8, $9, $10)",
                &[
                    &id,
                    &input.name,
                    &kind_str,
                    &input.parent_id,
                    &input.source,
                    &input.version_ns,
                    &input.file_path,
                    &input.intent,
                    &now,
                    &now,
                ],
            )
            .await
            .map_err(pg_err)?;

        self.get_entity(&id)
            .await?
            .ok_or_else(|| AivcsError::EntityNotFound(id))
    }

    async fn get_entity(&self, id: &str) -> Result<Option<Entity>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        Ok(Some(row_to_entity(&rows[0])))
    }

    async fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE name = $1 AND version_ns IS NOT DISTINCT FROM $2",
                &[&name, &version_ns],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        Ok(Some(row_to_entity(&rows[0])))
    }

    async fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity> {
        let existing = self
            .get_entity(id)
            .await?
            .ok_or_else(|| AivcsError::EntityNotFound(id.to_string()))?;

        // Validate state transition
        if let Some(new_state) = updates.state {
            if new_state != existing.state && !existing.state.can_transition_to(new_state) {
                return Err(AivcsError::InvalidEntityTransition {
                    from: existing.state.as_str().to_string(),
                    to: new_state.as_str().to_string(),
                });
            }
        }

        let client = self.conn().await?;

        // Track rename
        if let Some(ref new_name) = updates.name {
            if *new_name != existing.name {
                let now = Self::now_ms();
                client
                    .execute(
                        "INSERT INTO entity_previous_names (entity_id, name, renamed_at) VALUES ($1, $2, $3)",
                        &[&id, &existing.name, &now],
                    )
                    .await
                    .map_err(pg_err)?;
            }
        }

        // Build update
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
        let kind_str = kind.as_str().to_string();
        let state_str = state.as_str().to_string();

        client
            .execute(
                "UPDATE entities SET name = $1, kind = $2, parent_id = $3, source = $4,
                        state = $5, version_ns = $6, file_path = $7, intent = $8,
                        leading_comments = $9, trailing_comments = $10, modified_at = $11
                 WHERE id = $12",
                &[
                    &name,
                    &kind_str,
                    &parent_id,
                    &source,
                    &state_str,
                    &version_ns,
                    &file_path,
                    &intent,
                    &leading_comments,
                    &trailing_comments,
                    &now,
                    &id,
                ],
            )
            .await
            .map_err(pg_err)?;

        self.get_entity(id)
            .await?
            .ok_or_else(|| AivcsError::EntityNotFound(id.to_string()))
    }

    async fn delete_entity(&self, id: &str) -> Result<bool> {
        let client = self.conn().await?;
        let rows = client
            .execute("DELETE FROM entities WHERE id = $1", &[&id])
            .await
            .map_err(pg_err)?;
        Ok(rows > 0)
    }

    async fn list_entities(
        &self,
        kind: Option<EntityKind>,
        state: Option<EntityState>,
        parent_id: Option<&str>,
    ) -> Result<Vec<Entity>> {
        let client = self.conn().await?;

        let mut sql = String::from(
            "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                    intent, leading_comments, trailing_comments, created_at, modified_at
             FROM entities WHERE 1=1",
        );

        // Build dynamic params — tokio-postgres crate needs owned values
        let mut param_strs: Vec<String> = Vec::new();
        let mut param_idx = 0usize;

        if let Some(k) = kind {
            param_idx += 1;
            param_strs.push(k.as_str().to_string());
            sql.push_str(&format!(" AND kind = ${}", param_idx));
        }
        if let Some(s) = state {
            param_idx += 1;
            param_strs.push(s.as_str().to_string());
            sql.push_str(&format!(" AND state = ${}", param_idx));
        }
        if let Some(p) = parent_id {
            param_idx += 1;
            param_strs.push(p.to_string());
            sql.push_str(&format!(" AND parent_id = ${}", param_idx));
        }

        sql.push_str(" ORDER BY name");

        let params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
            param_strs.iter().map(|s| s as &(dyn tokio_postgres::types::ToSql + Sync)).collect();

        let rows = client.query(&sql, &params).await.map_err(pg_err)?;
        Ok(rows.iter().map(row_to_entity).collect())
    }

    async fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, name, kind, parent_id, source, state, version_ns, file_path,
                        intent, leading_comments, trailing_comments, created_at, modified_at
                 FROM entities WHERE file_path = $1 ORDER BY name",
                &[&file_path],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(row_to_entity).collect())
    }

    async fn get_entity_file_paths(&self) -> Result<Vec<String>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT DISTINCT file_path FROM entities WHERE file_path IS NOT NULL ORDER BY file_path",
                &[],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    // ================================================================
    // Relationship CRUD
    // ================================================================

    async fn create_relationship(&self, rel: &Relationship) -> Result<()> {
        let client = self.conn().await?;
        let rel_type_str = rel.rel_type.as_str().to_string();
        // Convert metadata to a JSON string and cast to JSONB in SQL.
        // Use CAST($5::text AS jsonb) to handle NULL properly.
        let metadata_json = rel.metadata.as_ref().map(|v| v.to_string());

        client
            .execute(
                "INSERT INTO relationships (from_id, to_id, type, ordinal, metadata)
                 VALUES ($1, $2, $3, $4, ($5::text)::jsonb)",
                &[
                    &rel.from_id,
                    &rel.to_id,
                    &rel_type_str,
                    &rel.ordinal,
                    &metadata_json,
                ],
            )
            .await
            .map_err(|e| {
                let msg = format!("{:?}", e);
                if msg.contains("duplicate key") || msg.contains("unique_violation") || msg.contains("unique constraint") {
                    AivcsError::DuplicateRelationship {
                        from_id: rel.from_id.clone(),
                        to_id: rel.to_id.clone(),
                        rel_type: rel.rel_type.as_str().to_string(),
                    }
                } else {
                    AivcsError::PostgresDatabase(msg)
                }
            })?;
        Ok(())
    }

    async fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT from_id, to_id, type, ordinal, metadata::text
                 FROM relationships WHERE from_id = $1 ORDER BY type, ordinal",
                &[&from_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(row_to_relationship).collect())
    }

    async fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT from_id, to_id, type, ordinal, metadata::text
                 FROM relationships WHERE to_id = $1 ORDER BY type, ordinal",
                &[&to_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(row_to_relationship).collect())
    }

    async fn delete_relationship(
        &self,
        from_id: &str,
        to_id: &str,
        rel_type: RelationshipType,
        ordinal: i32,
    ) -> Result<bool> {
        let client = self.conn().await?;
        let rel_type_str = rel_type.as_str().to_string();
        let rows = client
            .execute(
                "DELETE FROM relationships WHERE from_id = $1 AND to_id = $2 AND type = $3 AND ordinal = $4",
                &[&from_id, &to_id, &rel_type_str, &ordinal],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows > 0)
    }

    async fn delete_relationships_for(&self, entity_id: &str) -> Result<u64> {
        let client = self.conn().await?;
        let rows = client
            .execute(
                "DELETE FROM relationships WHERE from_id = $1 OR to_id = $1",
                &[&entity_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows)
    }

    // ================================================================
    // TypeNode CRUD
    // ================================================================

    async fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode> {
        let client = self.conn().await?;
        let now = Self::now_ms();
        let kind_str = input.kind.as_str().to_string();

        client
            .execute(
                "INSERT INTO type_nodes (id, kind, language, defined_by, package, version, created_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                &[
                    &input.id,
                    &kind_str,
                    &input.language,
                    &input.defined_by,
                    &input.package,
                    &input.version,
                    &now,
                ],
            )
            .await
            .map_err(pg_err)?;

        self.get_type_node(&input.id)
            .await?
            .ok_or_else(|| AivcsError::TypeNotFound(input.id))
    }

    async fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, kind, language, defined_by, package, version, created_at
                 FROM type_nodes WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        let row = &rows[0];
        Ok(Some(TypeNode {
            id: row.get(0),
            kind: TypeKind::from_str(&row.get::<_, String>(1)).unwrap_or(TypeKind::Primitive),
            language: row.get(2),
            defined_by: row.get(3),
            package: row.get(4),
            version: row.get(5),
            created_at: row.get(6),
        }))
    }

    async fn delete_type_node(&self, id: &str) -> Result<bool> {
        let client = self.conn().await?;
        let rows = client
            .execute("DELETE FROM type_nodes WHERE id = $1", &[&id])
            .await
            .map_err(pg_err)?;
        Ok(rows > 0)
    }

    // ================================================================
    // Chain CRUD
    // ================================================================

    async fn create_chain(&self, input: ChainInput) -> Result<Chain> {
        let client = self.conn().await?;
        let id = Self::new_id("ch");
        let now = Self::now_ms();
        let base_version = self.get_version().await?;

        let initial_phase = match input.chain_type {
            ChainType::Exploration | ChainType::Propagation => ChainPhase::Implement,
            ChainType::Transaction => ChainPhase::Define,
        };

        let type_str = input.chain_type.as_str().to_string();
        let phase_str = initial_phase.as_str().to_string();

        client
            .execute(
                "INSERT INTO chains (id, type, name, phase, author, started_at, base_version)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                &[
                    &id,
                    &type_str,
                    &input.name,
                    &phase_str,
                    &input.author,
                    &now,
                    &base_version,
                ],
            )
            .await
            .map_err(pg_err)?;

        self.get_chain(&id)
            .await?
            .ok_or_else(|| AivcsError::ChainNotFound(id))
    }

    async fn get_chain(&self, id: &str) -> Result<Option<Chain>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
                 FROM chains WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        Ok(Some(row_to_chain(&rows[0])))
    }

    async fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain> {
        let existing = self
            .get_chain(id)
            .await?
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
            Some(self.increment_version().await?)
        } else {
            existing.committed_version
        };

        let client = self.conn().await?;
        let phase_str = phase.as_str().to_string();
        client
            .execute(
                "UPDATE chains SET phase = $1, committed_at = $2, committed_version = $3 WHERE id = $4",
                &[&phase_str, &committed_at, &committed_version, &id],
            )
            .await
            .map_err(pg_err)?;

        self.get_chain(id)
            .await?
            .ok_or_else(|| AivcsError::ChainNotFound(id.to_string()))
    }

    async fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()> {
        let client = self.conn().await?;
        client
            .execute(
                "UPDATE chains SET adr_id = $1 WHERE id = $2",
                &[&adr_id, &chain_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(())
    }

    async fn list_chains(
        &self,
        chain_type: Option<ChainType>,
        phase: Option<ChainPhase>,
    ) -> Result<Vec<Chain>> {
        let client = self.conn().await?;
        let mut sql = String::from(
            "SELECT id, type, name, phase, author, adr_id, started_at, committed_at, base_version, committed_version
             FROM chains WHERE 1=1",
        );

        let mut param_strs: Vec<String> = Vec::new();
        let mut param_idx = 0usize;

        if let Some(ct) = chain_type {
            param_idx += 1;
            param_strs.push(ct.as_str().to_string());
            sql.push_str(&format!(" AND type = ${}", param_idx));
        }
        if let Some(p) = phase {
            param_idx += 1;
            param_strs.push(p.as_str().to_string());
            sql.push_str(&format!(" AND phase = ${}", param_idx));
        }

        sql.push_str(" ORDER BY started_at DESC");

        let params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
            param_strs.iter().map(|s| s as &(dyn tokio_postgres::types::ToSql + Sync)).collect();

        let rows = client.query(&sql, &params).await.map_err(pg_err)?;
        Ok(rows.iter().map(row_to_chain).collect())
    }

    async fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()> {
        let client = self.conn().await?;
        client
            .execute(
                "INSERT INTO chain_entities (chain_id, entity_id) VALUES ($1, $2)
                 ON CONFLICT DO NOTHING",
                &[&chain_id, &entity_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(())
    }

    async fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT entity_id FROM chain_entities WHERE chain_id = $1",
                &[&chain_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    // ================================================================
    // ADR CRUD
    // ================================================================

    async fn create_adr(&self, input: AdrInput) -> Result<Adr> {
        if input.adr_type == AdrType::Bugfix && input.root_cause.is_none() {
            return Err(AivcsError::MissingRootCause);
        }

        let client = self.conn().await?;
        let id = Self::new_id("adr");
        let now = Self::now_ms();
        let type_str = input.adr_type.as_str().to_string();

        client
            .execute(
                "INSERT INTO adrs (id, entity_id, chain_id, type, context, root_cause, created_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                &[
                    &id,
                    &input.entity_id,
                    &input.chain_id,
                    &type_str,
                    &input.context,
                    &input.root_cause,
                    &now,
                ],
            )
            .await
            .map_err(pg_err)?;

        // Insert acceptance criteria
        for (i, criterion) in input.acceptance_criteria.iter().enumerate() {
            client
                .execute(
                    "INSERT INTO adr_acceptance_criteria (adr_id, ordinal, criterion) VALUES ($1, $2, $3)",
                    &[&id, &(i as i32), &criterion],
                )
                .await
                .map_err(pg_err)?;
        }

        // Insert alternatives
        if let Some(alternatives) = &input.alternatives {
            for (i, alt) in alternatives.iter().enumerate() {
                client
                    .execute(
                        "INSERT INTO adr_alternatives (adr_id, ordinal, option_text, rejected) VALUES ($1, $2, $3, $4)",
                        &[&id, &(i as i32), &alt.option, &alt.rejected],
                    )
                    .await
                    .map_err(pg_err)?;
            }
        }

        // Insert consequences
        if let Some(consequences) = &input.consequences {
            for (i, consequence) in consequences.iter().enumerate() {
                client
                    .execute(
                        "INSERT INTO adr_consequences (adr_id, ordinal, consequence) VALUES ($1, $2, $3)",
                        &[&id, &(i as i32), &consequence],
                    )
                    .await
                    .map_err(pg_err)?;
            }
        }

        self.get_adr(&id)
            .await?
            .ok_or_else(|| AivcsError::AdrNotFound(id))
    }

    async fn get_adr(&self, id: &str) -> Result<Option<Adr>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, entity_id, chain_id, type, context, root_cause, created_at
                 FROM adrs WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        let row = &rows[0];
        let adr_id: String = row.get(0);
        let entity_id: String = row.get(1);
        let chain_id: String = row.get(2);
        let adr_type: String = row.get(3);
        let context: Option<String> = row.get(4);
        let root_cause: Option<String> = row.get(5);
        let created_at: i64 = row.get(6);

        // Load acceptance criteria
        let criteria_rows = client
            .query(
                "SELECT criterion FROM adr_acceptance_criteria WHERE adr_id = $1 ORDER BY ordinal",
                &[&adr_id],
            )
            .await
            .map_err(pg_err)?;
        let criteria: Vec<String> = criteria_rows.iter().map(|r| r.get(0)).collect();

        // Load alternatives
        let alt_rows = client
            .query(
                "SELECT option_text, rejected FROM adr_alternatives WHERE adr_id = $1 ORDER BY ordinal",
                &[&adr_id],
            )
            .await
            .map_err(pg_err)?;
        let alternatives: Vec<Alternative> = alt_rows
            .iter()
            .map(|r| Alternative {
                option: r.get(0),
                rejected: r.get(1),
            })
            .collect();

        // Load consequences
        let cons_rows = client
            .query(
                "SELECT consequence FROM adr_consequences WHERE adr_id = $1 ORDER BY ordinal",
                &[&adr_id],
            )
            .await
            .map_err(pg_err)?;
        let consequences: Vec<String> = cons_rows.iter().map(|r| r.get(0)).collect();

        Ok(Some(Adr {
            id: adr_id,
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

    async fn delete_adr(&self, id: &str) -> Result<bool> {
        let client = self.conn().await?;
        let rows = client
            .execute("DELETE FROM adrs WHERE id = $1", &[&id])
            .await
            .map_err(pg_err)?;
        Ok(rows > 0)
    }

    // ================================================================
    // Test Proves CRUD
    // ================================================================

    async fn create_test_proves(&self, adr_id: &str, proves: &[(i32, String)]) -> Result<()> {
        let client = self.conn().await?;
        for (criterion_ordinal, prove_text) in proves {
            client
                .execute(
                    "INSERT INTO test_proves (adr_id, criterion_ordinal, prove_text) VALUES ($1, $2, $3)",
                    &[&adr_id, criterion_ordinal, prove_text],
                )
                .await
                .map_err(pg_err)?;
        }
        Ok(())
    }

    async fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT criterion_ordinal, prove_text FROM test_proves
                 WHERE adr_id = $1 ORDER BY criterion_ordinal",
                &[&adr_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    async fn delete_test_proves(&self, adr_id: &str) -> Result<u64> {
        let client = self.conn().await?;
        let rows = client
            .execute("DELETE FROM test_proves WHERE adr_id = $1", &[&adr_id])
            .await
            .map_err(pg_err)?;
        Ok(rows)
    }

    // ================================================================
    // Entity Snapshot CRUD
    // ================================================================

    async fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot> {
        let client = self.conn().await?;
        let id = Self::new_id("snap");
        let now = Self::now_ms();
        let kind_str = entity.kind.as_str().to_string();
        let state_str = entity.state.as_str().to_string();

        client
            .execute(
                "INSERT INTO entity_snapshots (id, entity_id, chain_id, name, kind, state, source, file_path, version_ns, intent, snapshot_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                &[
                    &id,
                    &entity.id,
                    &chain_id,
                    &entity.name,
                    &kind_str,
                    &state_str,
                    &entity.source,
                    &entity.file_path,
                    &entity.version_ns,
                    &entity.intent,
                    &now,
                ],
            )
            .await
            .map_err(pg_err)?;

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

    async fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT id, entity_id, chain_id, name, kind, state, source, file_path, version_ns, intent, snapshot_at
                 FROM entity_snapshots WHERE entity_id = $1 ORDER BY snapshot_at DESC",
                &[&entity_id],
            )
            .await
            .map_err(pg_err)?;

        Ok(rows
            .iter()
            .map(|row| EntitySnapshot {
                id: row.get(0),
                entity_id: row.get(1),
                chain_id: row.get(2),
                name: row.get(3),
                kind: EntityKind::from_str(&row.get::<_, String>(4))
                    .unwrap_or(EntityKind::Function),
                state: EntityState::from_str(&row.get::<_, String>(5))
                    .unwrap_or(EntityState::Defined),
                source: row.get(6),
                file_path: row.get(7),
                version_ns: row.get(8),
                intent: row.get(9),
                snapshot_at: row.get(10),
            })
            .collect())
    }

    // ================================================================
    // Embedding CRUD
    // ================================================================

    async fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()> {
        let client = self.conn().await?;
        let now = Self::now_ms();
        // pgvector expects a vector type — use pgvector crate's Vector type
        let vec = pgvector::Vector::from(embedding.to_vec());
        client
            .execute(
                "INSERT INTO entity_embeddings (entity_id, embedding, updated_at)
                 VALUES ($1, $2, $3)
                 ON CONFLICT(entity_id) DO UPDATE SET embedding = $2, updated_at = $3",
                &[&entity_id, &vec, &now],
            )
            .await
            .map_err(pg_err)?;
        Ok(())
    }

    async fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT embedding FROM entity_embeddings WHERE entity_id = $1",
                &[&entity_id],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        let vec: pgvector::Vector = rows[0].get(0);
        Ok(Some(vec.to_vec()))
    }

    async fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT entity_id, embedding FROM entity_embeddings",
                &[],
            )
            .await
            .map_err(pg_err)?;

        Ok(rows
            .iter()
            .map(|row| {
                let id: String = row.get(0);
                let vec: pgvector::Vector = row.get(1);
                (id, vec.to_vec())
            })
            .collect())
    }

    async fn delete_embedding(&self, entity_id: &str) -> Result<bool> {
        let client = self.conn().await?;
        let rows = client
            .execute(
                "DELETE FROM entity_embeddings WHERE entity_id = $1",
                &[&entity_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows > 0)
    }

    async fn count_embeddings(&self) -> Result<usize> {
        let client = self.conn().await?;
        let row = client
            .query_one("SELECT COUNT(*) FROM entity_embeddings", &[])
            .await
            .map_err(pg_err)?;
        let count: i64 = row.get(0);
        Ok(count as usize)
    }

    // ================================================================
    // File Snapshot CRUD
    // ================================================================

    async fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()> {
        let client = self.conn().await?;
        let state_str = snapshot.state.as_str().to_string();
        client
            .execute(
                "INSERT INTO file_snapshots (file_path, content, hash, preamble, state, generated, rendered_at, materialized_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT(file_path) DO UPDATE SET
                    content = $2, hash = $3, preamble = $4, state = $5,
                    generated = $6, rendered_at = $7, materialized_at = $8",
                &[
                    &snapshot.file_path,
                    &snapshot.content,
                    &snapshot.hash,
                    &snapshot.preamble,
                    &state_str,
                    &snapshot.generated,
                    &snapshot.rendered_at,
                    &snapshot.materialized_at,
                ],
            )
            .await
            .map_err(pg_err)?;
        Ok(())
    }

    async fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT file_path, content, hash, preamble, state, generated, rendered_at, materialized_at
                 FROM file_snapshots WHERE file_path = $1",
                &[&file_path],
            )
            .await
            .map_err(pg_err)?;

        if rows.is_empty() {
            return Ok(None);
        }

        Ok(Some(row_to_file_snapshot(&rows[0])))
    }

    async fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>> {
        let client = self.conn().await?;

        let rows = if let Some(s) = state {
            let state_str = s.as_str().to_string();
            client
                .query(
                    "SELECT file_path, content, hash, preamble, state, generated, rendered_at, materialized_at
                     FROM file_snapshots WHERE state = $1 ORDER BY file_path",
                    &[&state_str],
                )
                .await
                .map_err(pg_err)?
        } else {
            client
                .query(
                    "SELECT file_path, content, hash, preamble, state, generated, rendered_at, materialized_at
                     FROM file_snapshots ORDER BY file_path",
                    &[],
                )
                .await
                .map_err(pg_err)?
        };

        Ok(rows.iter().map(row_to_file_snapshot).collect())
    }

    async fn update_file_snapshot_state(
        &self,
        file_path: &str,
        state: FileState,
        materialized_at: Option<i64>,
    ) -> Result<()> {
        let client = self.conn().await?;
        let state_str = state.as_str().to_string();
        client
            .execute(
                "UPDATE file_snapshots SET state = $1, materialized_at = $2 WHERE file_path = $3",
                &[&state_str, &materialized_at, &file_path],
            )
            .await
            .map_err(pg_err)?;
        Ok(())
    }

    async fn delete_file_snapshot(&self, file_path: &str) -> Result<bool> {
        let client = self.conn().await?;
        let rows = client
            .execute(
                "DELETE FROM file_snapshots WHERE file_path = $1",
                &[&file_path],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows > 0)
    }

    // ================================================================
    // Conflict Detection
    // ================================================================

    async fn detect_version_conflicts(
        &self,
        chain_id: &str,
        base_version: i64,
    ) -> Result<Vec<String>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT DISTINCT ce.entity_id FROM chains c
                 JOIN chain_entities ce ON ce.chain_id = c.id
                 WHERE c.phase = 'COMMITTED'
                   AND c.committed_version > $1
                   AND ce.entity_id IN (SELECT entity_id FROM chain_entities WHERE chain_id = $2)",
                &[&base_version, &chain_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>> {
        let client = self.conn().await?;
        let rows = client
            .query(
                "SELECT DISTINCT ce.entity_id FROM chains c
                 JOIN chain_entities ce ON ce.chain_id = c.id
                 WHERE c.id != $1
                   AND c.phase IN ('DEFINE', 'SPECIFY', 'IMPLEMENT', 'BLOCKED')
                   AND ce.entity_id IN (SELECT entity_id FROM chain_entities WHERE chain_id = $1)",
                &[&chain_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()> {
        let client = self.conn().await?;
        client
            .execute(
                "UPDATE chains SET base_version = $1 WHERE id = $2",
                &[&new_base, &chain_id],
            )
            .await
            .map_err(pg_err)?;
        Ok(())
    }
}

// ================================================================
// Row conversion helpers
// ================================================================

fn row_to_entity(row: &tokio_postgres::Row) -> Entity {
    Entity {
        id: row.get(0),
        name: row.get(1),
        kind: EntityKind::from_str(&row.get::<_, String>(2)).unwrap_or(EntityKind::Function),
        parent_id: row.get(3),
        source: row.get(4),
        state: EntityState::from_str(&row.get::<_, String>(5)).unwrap_or(EntityState::Defined),
        version_ns: row.get(6),
        file_path: row.get(7),
        intent: row.get(8),
        leading_comments: row.get(9),
        trailing_comments: row.get(10),
        created_at: row.get(11),
        modified_at: row.get(12),
    }
}

fn row_to_relationship(row: &tokio_postgres::Row) -> Relationship {
    let metadata_str: Option<String> = row.get(4);
    let metadata = metadata_str.and_then(|s| serde_json::from_str(&s).ok());
    Relationship {
        from_id: row.get(0),
        to_id: row.get(1),
        rel_type: RelationshipType::from_str(&row.get::<_, String>(2))
            .unwrap_or(RelationshipType::Calls),
        ordinal: row.get(3),
        metadata,
    }
}

fn row_to_chain(row: &tokio_postgres::Row) -> Chain {
    Chain {
        id: row.get(0),
        chain_type: ChainType::from_str(&row.get::<_, String>(1))
            .unwrap_or(ChainType::Transaction),
        name: row.get(2),
        phase: ChainPhase::from_str(&row.get::<_, String>(3)).unwrap_or(ChainPhase::Define),
        author: row.get(4),
        adr_id: row.get(5),
        started_at: row.get(6),
        committed_at: row.get(7),
        base_version: row.get(8),
        committed_version: row.get(9),
    }
}

fn row_to_file_snapshot(row: &tokio_postgres::Row) -> FileSnapshot {
    FileSnapshot {
        file_path: row.get(0),
        content: row.get(1),
        hash: row.get(2),
        preamble: row.get(3),
        state: FileState::from_str(&row.get::<_, String>(4)).unwrap_or(FileState::Missing),
        generated: row.get(5),
        rendered_at: row.get(6),
        materialized_at: row.get(7),
    }
}

/// Convert a tokio-postgres error to our error type.
fn pg_err(e: tokio_postgres::Error) -> AivcsError {
    AivcsError::PostgresDatabase(e.to_string())
}
