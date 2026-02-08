mod sqlite;
mod migrations;

#[cfg(feature = "postgresql")]
mod postgres;
#[cfg(feature = "postgresql")]
mod pg_migrations;

pub use sqlite::SqliteStorage;

#[cfg(feature = "postgresql")]
pub use self::postgres::PostgresStorage;

use crate::error::Result;
use crate::model::*;

/// Backend-agnostic storage interface for AI-VCS.
///
/// All storage backends (SQLite, PostgreSQL) implement this trait.
/// Callers use `&dyn Storage` to remain backend-independent.
pub trait Storage {
    // ================================================================
    // Storage Meta
    // ================================================================

    fn get_version(&self) -> Result<i64>;
    fn increment_version(&self) -> Result<i64>;

    // ================================================================
    // Entity CRUD
    // ================================================================

    fn create_entity(&self, input: EntityInput) -> Result<Entity>;
    fn get_entity(&self, id: &str) -> Result<Option<Entity>>;
    fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>>;
    fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity>;
    fn delete_entity(&self, id: &str) -> Result<bool>;
    fn list_entities(
        &self,
        kind: Option<EntityKind>,
        state: Option<EntityState>,
        parent_id: Option<&str>,
    ) -> Result<Vec<Entity>>;
    fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>>;
    fn get_entity_file_paths(&self) -> Result<Vec<String>>;

    // ================================================================
    // Relationship CRUD
    // ================================================================

    fn create_relationship(&self, rel: &Relationship) -> Result<()>;
    fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>>;
    fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>>;
    fn delete_relationship(
        &self,
        from_id: &str,
        to_id: &str,
        rel_type: RelationshipType,
        ordinal: i32,
    ) -> Result<bool>;
    fn delete_relationships_for(&self, entity_id: &str) -> Result<u64>;

    // ================================================================
    // TypeNode CRUD
    // ================================================================

    fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode>;
    fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>>;
    fn delete_type_node(&self, id: &str) -> Result<bool>;

    // ================================================================
    // Chain CRUD
    // ================================================================

    fn create_chain(&self, input: ChainInput) -> Result<Chain>;
    fn get_chain(&self, id: &str) -> Result<Option<Chain>>;
    fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain>;
    fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()>;
    fn list_chains(
        &self,
        chain_type: Option<ChainType>,
        phase: Option<ChainPhase>,
    ) -> Result<Vec<Chain>>;
    fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()>;
    fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>>;

    // ================================================================
    // ADR CRUD
    // ================================================================

    fn create_adr(&self, input: AdrInput) -> Result<Adr>;
    fn get_adr(&self, id: &str) -> Result<Option<Adr>>;
    fn delete_adr(&self, id: &str) -> Result<bool>;

    // ================================================================
    // Test Proves CRUD
    // ================================================================

    fn create_test_proves(&self, adr_id: &str, proves: &[(i32, &str)]) -> Result<()>;
    fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>>;
    fn delete_test_proves(&self, adr_id: &str) -> Result<u64>;

    // ================================================================
    // Entity Snapshot CRUD
    // ================================================================

    fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot>;
    fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>>;

    // ================================================================
    // Embedding CRUD
    // ================================================================

    fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()>;
    fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>>;
    fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>>;
    fn delete_embedding(&self, entity_id: &str) -> Result<bool>;
    fn count_embeddings(&self) -> Result<usize>;

    // ================================================================
    // File Snapshot CRUD
    // ================================================================

    fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()>;
    fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>>;
    fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>>;
    fn update_file_snapshot_state(
        &self,
        file_path: &str,
        state: FileState,
        materialized_at: Option<i64>,
    ) -> Result<()>;
    fn delete_file_snapshot(&self, file_path: &str) -> Result<bool>;

    // ================================================================
    // Conflict Detection
    // ================================================================

    fn detect_version_conflicts(&self, chain_id: &str, base_version: i64) -> Result<Vec<String>>;
    fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>>;
    fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()>;
}

/// Blanket impl so `Box<dyn Storage>` can be used wherever `&dyn Storage` is expected.
impl Storage for Box<dyn Storage> {
    fn get_version(&self) -> Result<i64> { (**self).get_version() }
    fn increment_version(&self) -> Result<i64> { (**self).increment_version() }
    fn create_entity(&self, input: EntityInput) -> Result<Entity> { (**self).create_entity(input) }
    fn get_entity(&self, id: &str) -> Result<Option<Entity>> { (**self).get_entity(id) }
    fn get_entity_by_name(&self, name: &str, version_ns: Option<&str>) -> Result<Option<Entity>> { (**self).get_entity_by_name(name, version_ns) }
    fn update_entity(&self, id: &str, updates: EntityUpdate) -> Result<Entity> { (**self).update_entity(id, updates) }
    fn delete_entity(&self, id: &str) -> Result<bool> { (**self).delete_entity(id) }
    fn list_entities(&self, kind: Option<EntityKind>, state: Option<EntityState>, parent_id: Option<&str>) -> Result<Vec<Entity>> { (**self).list_entities(kind, state, parent_id) }
    fn get_entities_for_file(&self, file_path: &str) -> Result<Vec<Entity>> { (**self).get_entities_for_file(file_path) }
    fn get_entity_file_paths(&self) -> Result<Vec<String>> { (**self).get_entity_file_paths() }
    fn create_relationship(&self, rel: &Relationship) -> Result<()> { (**self).create_relationship(rel) }
    fn get_relationships_from(&self, from_id: &str) -> Result<Vec<Relationship>> { (**self).get_relationships_from(from_id) }
    fn get_relationships_to(&self, to_id: &str) -> Result<Vec<Relationship>> { (**self).get_relationships_to(to_id) }
    fn delete_relationship(&self, from_id: &str, to_id: &str, rel_type: RelationshipType, ordinal: i32) -> Result<bool> { (**self).delete_relationship(from_id, to_id, rel_type, ordinal) }
    fn delete_relationships_for(&self, entity_id: &str) -> Result<u64> { (**self).delete_relationships_for(entity_id) }
    fn create_type_node(&self, input: TypeNodeInput) -> Result<TypeNode> { (**self).create_type_node(input) }
    fn get_type_node(&self, id: &str) -> Result<Option<TypeNode>> { (**self).get_type_node(id) }
    fn delete_type_node(&self, id: &str) -> Result<bool> { (**self).delete_type_node(id) }
    fn create_chain(&self, input: ChainInput) -> Result<Chain> { (**self).create_chain(input) }
    fn get_chain(&self, id: &str) -> Result<Option<Chain>> { (**self).get_chain(id) }
    fn update_chain_phase(&self, id: &str, phase: ChainPhase) -> Result<Chain> { (**self).update_chain_phase(id, phase) }
    fn set_chain_adr(&self, chain_id: &str, adr_id: &str) -> Result<()> { (**self).set_chain_adr(chain_id, adr_id) }
    fn list_chains(&self, chain_type: Option<ChainType>, phase: Option<ChainPhase>) -> Result<Vec<Chain>> { (**self).list_chains(chain_type, phase) }
    fn add_chain_entity(&self, chain_id: &str, entity_id: &str) -> Result<()> { (**self).add_chain_entity(chain_id, entity_id) }
    fn get_chain_entities(&self, chain_id: &str) -> Result<Vec<String>> { (**self).get_chain_entities(chain_id) }
    fn create_adr(&self, input: AdrInput) -> Result<Adr> { (**self).create_adr(input) }
    fn get_adr(&self, id: &str) -> Result<Option<Adr>> { (**self).get_adr(id) }
    fn delete_adr(&self, id: &str) -> Result<bool> { (**self).delete_adr(id) }
    fn create_test_proves(&self, adr_id: &str, proves: &[(i32, &str)]) -> Result<()> { (**self).create_test_proves(adr_id, proves) }
    fn get_test_proves(&self, adr_id: &str) -> Result<Vec<(i32, String)>> { (**self).get_test_proves(adr_id) }
    fn delete_test_proves(&self, adr_id: &str) -> Result<u64> { (**self).delete_test_proves(adr_id) }
    fn create_entity_snapshot(&self, entity: &Entity, chain_id: &str) -> Result<EntitySnapshot> { (**self).create_entity_snapshot(entity, chain_id) }
    fn get_entity_snapshots(&self, entity_id: &str) -> Result<Vec<EntitySnapshot>> { (**self).get_entity_snapshots(entity_id) }
    fn upsert_embedding(&self, entity_id: &str, embedding: &[f32]) -> Result<()> { (**self).upsert_embedding(entity_id, embedding) }
    fn get_embedding(&self, entity_id: &str) -> Result<Option<Vec<f32>>> { (**self).get_embedding(entity_id) }
    fn get_all_embeddings(&self) -> Result<Vec<(String, Vec<f32>)>> { (**self).get_all_embeddings() }
    fn delete_embedding(&self, entity_id: &str) -> Result<bool> { (**self).delete_embedding(entity_id) }
    fn count_embeddings(&self) -> Result<usize> { (**self).count_embeddings() }
    fn upsert_file_snapshot(&self, snapshot: &FileSnapshot) -> Result<()> { (**self).upsert_file_snapshot(snapshot) }
    fn get_file_snapshot(&self, file_path: &str) -> Result<Option<FileSnapshot>> { (**self).get_file_snapshot(file_path) }
    fn list_file_snapshots(&self, state: Option<FileState>) -> Result<Vec<FileSnapshot>> { (**self).list_file_snapshots(state) }
    fn update_file_snapshot_state(&self, file_path: &str, state: FileState, materialized_at: Option<i64>) -> Result<()> { (**self).update_file_snapshot_state(file_path, state, materialized_at) }
    fn delete_file_snapshot(&self, file_path: &str) -> Result<bool> { (**self).delete_file_snapshot(file_path) }
    fn detect_version_conflicts(&self, chain_id: &str, base_version: i64) -> Result<Vec<String>> { (**self).detect_version_conflicts(chain_id, base_version) }
    fn detect_active_conflicts(&self, chain_id: &str) -> Result<Vec<String>> { (**self).detect_active_conflicts(chain_id) }
    fn update_chain_base_version(&self, chain_id: &str, new_base: i64) -> Result<()> { (**self).update_chain_base_version(chain_id, new_base) }
}
