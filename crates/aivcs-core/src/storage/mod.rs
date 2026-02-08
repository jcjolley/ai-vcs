mod sqlite;
mod migrations;

#[cfg(feature = "postgresql")]
mod postgres;
#[cfg(feature = "postgresql")]
mod pg_migrations;

pub use sqlite::SqliteStorage;

#[cfg(feature = "postgresql")]
pub use self::postgres::PostgresStorage;

use async_trait::async_trait;
use crate::error::Result;
use crate::model::*;

/// Backend-agnostic storage interface for AI-VCS.
///
/// All storage backends (SQLite, PostgreSQL) implement this trait.
/// Callers use `&dyn Storage` to remain backend-independent.
#[async_trait]
pub trait Storage: Send + Sync {
    // ================================================================
    // Storage Meta
    // ================================================================

    async fn get_version(&self) -> Result<i64>;
    async fn increment_version(&self) -> Result<i64>;

    // ================================================================
    // Entity CRUD
    // ================================================================

    async fn create_entity(&self, input: EntityInput) -> Result<Entity>;
    async fn get_entity(&self, id: &str) -> Result<Option<Entity>>;
    async fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>>;
    async fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity>;
    async fn delete_entity(&self, id: &str) -> Result<bool>;
    async fn list_entities(
        &self,
        kind: Option<EntityKind>,
        state: Option<EntityState>,
        parent_id: Option<&str>,
    ) -> Result<Vec<Entity>>;
    async fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>>;
    async fn get_entity_file_paths(&self) -> Result<Vec<String>>;

    // ================================================================
    // Relationship CRUD
    // ================================================================

    async fn create_relationship(&self, rel: &Relationship) -> Result<()>;
    async fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>>;
    async fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>>;
    async fn delete_relationship(
        &self,
        from_id: &str,
        to_id: &str,
        rel_type: RelationshipType,
        ordinal: i32,
    ) -> Result<bool>;
    async fn delete_relationships_for(&self, entity_id: &str) -> Result<u64>;

    // ================================================================
    // TypeNode CRUD
    // ================================================================

    async fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode>;
    async fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>>;
    async fn delete_type_node(&self, id: &str) -> Result<bool>;

    // ================================================================
    // Chain CRUD
    // ================================================================

    async fn create_chain(&self, input: ChainInput) -> Result<Chain>;
    async fn get_chain(&self, id: &str) -> Result<Option<Chain>>;
    async fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain>;
    async fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()>;
    async fn list_chains(
        &self,
        chain_type: Option<ChainType>,
        phase: Option<ChainPhase>,
    ) -> Result<Vec<Chain>>;
    async fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()>;
    async fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>>;

    // ================================================================
    // ADR CRUD
    // ================================================================

    async fn create_adr(&self, input: AdrInput) -> Result<Adr>;
    async fn get_adr(&self, id: &str) -> Result<Option<Adr>>;
    async fn delete_adr(&self, id: &str) -> Result<bool>;

    // ================================================================
    // Test Proves CRUD
    // ================================================================

    async fn create_test_proves(&self, adr_id: &str, proves: &[(i32, String)]) -> Result<()>;
    async fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>>;
    async fn delete_test_proves(&self, adr_id: &str) -> Result<u64>;

    // ================================================================
    // Entity Snapshot CRUD
    // ================================================================

    async fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot>;
    async fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>>;

    // ================================================================
    // Embedding CRUD
    // ================================================================

    async fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()>;
    async fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>>;
    async fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>>;
    async fn delete_embedding(&self, entity_id: &str) -> Result<bool>;
    async fn count_embeddings(&self) -> Result<usize>;

    // ================================================================
    // File Snapshot CRUD
    // ================================================================

    async fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()>;
    async fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>>;
    async fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>>;
    async fn update_file_snapshot_state(
        &self,
        file_path: &str,
        state: FileState,
        materialized_at: Option<i64>,
    ) -> Result<()>;
    async fn delete_file_snapshot(&self, file_path: &str) -> Result<bool>;

    // ================================================================
    // Conflict Detection
    // ================================================================

    async fn detect_version_conflicts(&self, chain_id: &str, base_version: i64) -> Result<Vec<String>>;
    async fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>>;
    async fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()>;
}

/// Blanket impl so `Box<dyn Storage>` can be used wherever `&dyn Storage` is expected.
#[async_trait]
impl Storage for Box<dyn Storage> {
    async fn get_version(&self) -> Result<i64> { (**self).get_version().await }
    async fn increment_version(&self) -> Result<i64> { (**self).increment_version().await }
    async fn create_entity(&self, input: EntityInput) -> Result<Entity> { (**self).create_entity(input).await }
    async fn get_entity(&self, id: &str) -> Result<Option<Entity>> { (**self).get_entity(id).await }
    async fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>> { (**self).get_entity_by_name(name, version_ns).await }
    async fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity> { (**self).update_entity(id, updates).await }
    async fn delete_entity(&self, id: &str) -> Result<bool> { (**self).delete_entity(id).await }
    async fn list_entities(&self, kind: Option<EntityKind>, state: Option<EntityState>, parent_id: Option<&str>) -> Result<Vec<Entity>> { (**self).list_entities(kind, state, parent_id).await }
    async fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>> { (**self).get_entities_for_file(file_path).await }
    async fn get_entity_file_paths(&self) -> Result<Vec<String>> { (**self).get_entity_file_paths().await }
    async fn create_relationship(&self, rel: &Relationship) -> Result<()> { (**self).create_relationship(rel).await }
    async fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>> { (**self).get_relationships_from(from_id).await }
    async fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>> { (**self).get_relationships_to(to_id).await }
    async fn delete_relationship(&self, from_id: &str, to_id: &str, rel_type: RelationshipType, ordinal: i32) -> Result<bool> { (**self).delete_relationship(from_id, to_id, rel_type, ordinal).await }
    async fn delete_relationships_for(&self, entity_id: &str) -> Result<u64> { (**self).delete_relationships_for(entity_id).await }
    async fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode> { (**self).create_type_node(input).await }
    async fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>> { (**self).get_type_node(id).await }
    async fn delete_type_node(&self, id: &str) -> Result<bool> { (**self).delete_type_node(id).await }
    async fn create_chain(&self, input: ChainInput) -> Result<Chain> { (**self).create_chain(input).await }
    async fn get_chain(&self, id: &str) -> Result<Option<Chain>> { (**self).get_chain(id).await }
    async fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain> { (**self).update_chain_phase(id, phase).await }
    async fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()> { (**self).set_chain_adr(chain_id, adr_id).await }
    async fn list_chains(&self, chain_type: Option<ChainType>, phase: Option<ChainPhase>) -> Result<Vec<Chain>> { (**self).list_chains(chain_type, phase).await }
    async fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()> { (**self).add_chain_entity(chain_id, entity_id).await }
    async fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>> { (**self).get_chain_entities(chain_id).await }
    async fn create_adr(&self, input: AdrInput) -> Result<Adr> { (**self).create_adr(input).await }
    async fn get_adr(&self, id: &str) -> Result<Option<Adr>> { (**self).get_adr(id).await }
    async fn delete_adr(&self, id: &str) -> Result<bool> { (**self).delete_adr(id).await }
    async fn create_test_proves(&self, adr_id: &str, proves: &[(i32, String)]) -> Result<()> { (**self).create_test_proves(adr_id, proves).await }
    async fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>> { (**self).get_test_proves(adr_id).await }
    async fn delete_test_proves(&self, adr_id: &str) -> Result<u64> { (**self).delete_test_proves(adr_id).await }
    async fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot> { (**self).create_entity_snapshot(entity, chain_id).await }
    async fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>> { (**self).get_entity_snapshots(entity_id).await }
    async fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()> { (**self).upsert_embedding(entity_id, embedding).await }
    async fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>> { (**self).get_embedding(entity_id).await }
    async fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>> { (**self).get_all_embeddings().await }
    async fn delete_embedding(&self, entity_id: &str) -> Result<bool> { (**self).delete_embedding(entity_id).await }
    async fn count_embeddings(&self) -> Result<usize> { (**self).count_embeddings().await }
    async fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()> { (**self).upsert_file_snapshot(snapshot).await }
    async fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>> { (**self).get_file_snapshot(file_path).await }
    async fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>> { (**self).list_file_snapshots(state).await }
    async fn update_file_snapshot_state(&self, file_path: &str, state: FileState, materialized_at: Option<i64>) -> Result<()> { (**self).update_file_snapshot_state(file_path, state, materialized_at).await }
    async fn delete_file_snapshot(&self, file_path: &str) -> Result<bool> { (**self).delete_file_snapshot(file_path).await }
    async fn detect_version_conflicts(&self, chain_id: &str, base_version: i64) -> Result<Vec<String>> { (**self).detect_version_conflicts(chain_id, base_version).await }
    async fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>> { (**self).detect_active_conflicts(chain_id).await }
    async fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()> { (**self).update_chain_base_version(chain_id, new_base).await }
}
