//! PostgreSQL integration tests for AI-VCS storage.
//!
//! Requires:
//! - A running PostgreSQL instance
//! - `TEST_PG_URL` env var (e.g., "postgresql:///bobiverse_memory")
//! - The `postgresql` feature enabled
//!
//! Run with:
//!   TEST_PG_URL="postgresql:///bobiverse_memory" cargo test --features postgresql -p aivcs-core --test postgres_tests

#![cfg(feature = "postgresql")]

use aivcs_core::model::*;
use aivcs_core::storage::{PostgresStorage, Storage};

/// Get a test storage with a unique schema (prevents test interference).
async fn test_storage() -> PostgresStorage {
    let url = std::env::var("TEST_PG_URL")
        .unwrap_or_else(|_| "host=/run/postgresql dbname=bobiverse_memory".to_string());

    // Use a unique schema per test run to avoid collisions
    let schema = format!(
        "aivcs_test_{}",
        ulid::Ulid::new().to_string().to_lowercase()
    );

    PostgresStorage::connect_with_schema(&url, &schema)
        .await
        .expect("Failed to connect to PostgreSQL")
}

// ================================================================
// Storage Meta
// ================================================================

#[tokio::test]
async fn test_version_counter() {
    let storage = test_storage().await;
    let v0 = storage.get_version().await.unwrap();
    assert_eq!(v0, 0);

    let v1 = storage.increment_version().await.unwrap();
    assert_eq!(v1, 1);

    let v2 = storage.increment_version().await.unwrap();
    assert_eq!(v2, 2);

    assert_eq!(storage.get_version().await.unwrap(), 2);
}

// ================================================================
// Entity CRUD
// ================================================================

#[tokio::test]
async fn test_create_and_get_entity() {
    let storage = test_storage().await;

    let input = EntityInput {
        name: "my_function".to_string(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("fn my_function() {}".to_string()),
        version_ns: None,
        file_path: Some("src/lib.rs".to_string()),
        intent: Some("Test entity".to_string()),
    };

    let entity = storage.create_entity(input).await.unwrap();
    assert_eq!(entity.name, "my_function");
    assert_eq!(entity.kind, EntityKind::Function);
    assert_eq!(entity.state, EntityState::Defined);
    assert!(entity.id.starts_with("ent_"));

    let fetched = storage.get_entity(&entity.id).await.unwrap().unwrap();
    assert_eq!(fetched.name, "my_function");
    assert_eq!(fetched.intent.as_deref(), Some("Test entity"));
}

#[tokio::test]
async fn test_duplicate_entity_name_rejected() {
    let storage = test_storage().await;

    let input = EntityInput {
        name: "duplicate_name".to_string(),
        kind: EntityKind::Function,
        parent_id: None,
        source: None,
        version_ns: None,
        file_path: None,
        intent: None,
    };

    storage.create_entity(input.clone()).await.unwrap();
    let err = storage.create_entity(input).await.unwrap_err();
    assert!(
        err.to_string().contains("duplicate entity name"),
        "Expected duplicate error, got: {}",
        err
    );
}

#[tokio::test]
async fn test_get_entity_by_name() {
    let storage = test_storage().await;

    let input = EntityInput {
        name: "named_entity".to_string(),
        kind: EntityKind::Class,
        parent_id: None,
        source: None,
        version_ns: Some("v1".to_string()),
        file_path: None,
        intent: None,
    };

    let entity = storage.create_entity(input).await.unwrap();
    let found = storage
        .get_entity_by_name("named_entity", Some("v1"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id, entity.id);

    let not_found = storage
        .get_entity_by_name("named_entity", Some("v2"))
        .await
        .unwrap();
    assert!(not_found.is_none());
}

#[tokio::test]
async fn test_update_entity() {
    let storage = test_storage().await;

    let input = EntityInput {
        name: "updatable".to_string(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("fn updatable() {}".to_string()),
        version_ns: None,
        file_path: None,
        intent: None,
    };

    let entity = storage.create_entity(input).await.unwrap();

    let updates = EntityUpdate {
        name: Some("updated_name".to_string()),
        source: Some(Some("fn updated_name() { 42 }".to_string())),
        state: Some(EntityState::Implemented),
        ..Default::default()
    };

    let updated = storage.update_entity(&entity.id, updates).await.unwrap();
    assert_eq!(updated.name, "updated_name");
    assert_eq!(updated.state, EntityState::Implemented);
}

#[tokio::test]
async fn test_delete_entity() {
    let storage = test_storage().await;

    let input = EntityInput {
        name: "deletable".to_string(),
        kind: EntityKind::Function,
        parent_id: None,
        source: None,
        version_ns: None,
        file_path: None,
        intent: None,
    };

    let entity = storage.create_entity(input).await.unwrap();
    assert!(storage.delete_entity(&entity.id).await.unwrap());
    assert!(storage.get_entity(&entity.id).await.unwrap().is_none());
}

#[tokio::test]
async fn test_list_entities() {
    let storage = test_storage().await;

    for name in ["fn_a", "fn_b", "cls_c"] {
        let kind = if name.starts_with("fn") {
            EntityKind::Function
        } else {
            EntityKind::Class
        };
        storage
            .create_entity(EntityInput {
                name: name.to_string(),
                kind,
                parent_id: None,
                source: None,
                version_ns: None,
                file_path: None,
                intent: None,
            })
            .await
            .unwrap();
    }

    let all = storage.list_entities(None, None, None).await.unwrap();
    assert_eq!(all.len(), 3);

    let fns = storage
        .list_entities(Some(EntityKind::Function), None, None)
        .await
        .unwrap();
    assert_eq!(fns.len(), 2);
}

// ================================================================
// Relationship CRUD
// ================================================================

#[tokio::test]
async fn test_create_and_query_relationships() {
    let storage = test_storage().await;

    let e1 = storage
        .create_entity(EntityInput {
            name: "caller".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            version_ns: None,
            file_path: None,
            intent: None,
        })
        .await
        .unwrap();

    let e2 = storage
        .create_entity(EntityInput {
            name: "callee".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            version_ns: None,
            file_path: None,
            intent: None,
        })
        .await
        .unwrap();

    let rel = Relationship {
        from_id: e1.id.clone(),
        to_id: e2.id.clone(),
        rel_type: RelationshipType::Calls,
        ordinal: 0,
        metadata: None,
    };

    storage.create_relationship(&rel).await.unwrap();

    let from_rels = storage.get_relationships_from(&e1.id).await.unwrap();
    assert_eq!(from_rels.len(), 1);
    assert_eq!(from_rels[0].to_id, e2.id);

    let to_rels = storage.get_relationships_to(&e2.id).await.unwrap();
    assert_eq!(to_rels.len(), 1);
    assert_eq!(to_rels[0].from_id, e1.id);
}

// ================================================================
// Chain CRUD
// ================================================================

#[tokio::test]
async fn test_chain_lifecycle() {
    let storage = test_storage().await;

    let entity = storage
        .create_entity(EntityInput {
            name: "chain_entity".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            version_ns: None,
            file_path: None,
            intent: None,
        })
        .await
        .unwrap();

    let chain = storage
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "test-chain".to_string(),
            author: Some("test".to_string()),
        })
        .await
        .unwrap();

    assert_eq!(chain.phase, ChainPhase::Define);
    assert!(chain.id.starts_with("ch_"));

    // Add entity to chain
    storage.add_chain_entity(&chain.id, &entity.id).await.unwrap();
    let entities = storage.get_chain_entities(&chain.id).await.unwrap();
    assert_eq!(entities.len(), 1);

    // Update phase
    let committed = storage
        .update_chain_phase(&chain.id, ChainPhase::Committed)
        .await
        .unwrap();
    assert_eq!(committed.phase, ChainPhase::Committed);
    assert!(committed.committed_at.is_some());
    assert!(committed.committed_version.is_some());
}

// ================================================================
// Entity Snapshot CRUD
// ================================================================

#[tokio::test]
async fn test_entity_snapshots() {
    let storage = test_storage().await;

    let entity = storage
        .create_entity(EntityInput {
            name: "snappable".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("fn snappable() {}".to_string()),
            version_ns: None,
            file_path: Some("src/lib.rs".to_string()),
            intent: Some("test snapshot".to_string()),
        })
        .await
        .unwrap();

    let chain = storage
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "snap-chain".to_string(),
            author: None,
        })
        .await
        .unwrap();

    let snap = storage.create_entity_snapshot(&entity, &chain.id).await.unwrap();
    assert!(snap.id.starts_with("snap_"));
    assert_eq!(snap.name, "snappable");
    assert_eq!(snap.intent.as_deref(), Some("test snapshot"));

    let snaps = storage.get_entity_snapshots(&entity.id).await.unwrap();
    assert_eq!(snaps.len(), 1);
}

// ================================================================
// Embedding CRUD
// ================================================================

#[tokio::test]
async fn test_embedding_crud() {
    let storage = test_storage().await;

    let entity = storage
        .create_entity(EntityInput {
            name: "embeddable".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            version_ns: None,
            file_path: None,
            intent: None,
        })
        .await
        .unwrap();

    // Create a 384-dim embedding
    let embedding: Vec<f32> = (0..384).map(|i| i as f32 / 384.0).collect();
    storage
        .upsert_embedding(&entity.id, &embedding)
        .await
        .unwrap();

    assert_eq!(storage.count_embeddings().await.unwrap(), 1);

    let fetched = storage.get_embedding(&entity.id).await.unwrap().unwrap();
    assert_eq!(fetched.len(), 384);
    assert!((fetched[0] - 0.0).abs() < 0.001);
    assert!((fetched[383] - 383.0 / 384.0).abs() < 0.001);

    // Upsert (update)
    let new_embedding: Vec<f32> = (0..384).map(|i| (i as f32 + 1.0) / 384.0).collect();
    storage
        .upsert_embedding(&entity.id, &new_embedding)
        .await
        .unwrap();
    assert_eq!(storage.count_embeddings().await.unwrap(), 1); // still 1

    // Get all
    let all = storage.get_all_embeddings().await.unwrap();
    assert_eq!(all.len(), 1);

    // Delete
    assert!(storage.delete_embedding(&entity.id).await.unwrap());
    assert_eq!(storage.count_embeddings().await.unwrap(), 0);
}

// ================================================================
// File Snapshot CRUD
// ================================================================

#[tokio::test]
async fn test_file_snapshot_crud() {
    let storage = test_storage().await;

    let snapshot = FileSnapshot {
        file_path: "src/main.rs".to_string(),
        content: "fn main() {}".to_string(),
        hash: "abc123".to_string(),
        preamble: None,
        state: FileState::SnapshotOnly,
        generated: true,
        rendered_at: 1000,
        materialized_at: None,
    };

    storage.upsert_file_snapshot(&snapshot).await.unwrap();

    let fetched = storage
        .get_file_snapshot("src/main.rs")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.content, "fn main() {}");
    assert_eq!(fetched.state, FileState::SnapshotOnly);
    assert!(fetched.generated);

    // Update state
    storage
        .update_file_snapshot_state("src/main.rs", FileState::Materialized, Some(2000))
        .await
        .unwrap();
    let updated = storage
        .get_file_snapshot("src/main.rs")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.state, FileState::Materialized);
    assert_eq!(updated.materialized_at, Some(2000));

    // List by state
    let materialized = storage
        .list_file_snapshots(Some(FileState::Materialized))
        .await
        .unwrap();
    assert_eq!(materialized.len(), 1);

    // Delete
    assert!(storage.delete_file_snapshot("src/main.rs").await.unwrap());
    assert!(storage.get_file_snapshot("src/main.rs").await.unwrap().is_none());
}

// ================================================================
// ADR + Test Proves
// ================================================================

#[tokio::test]
async fn test_adr_lifecycle() {
    let storage = test_storage().await;

    let entity = storage
        .create_entity(EntityInput {
            name: "adr_target".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            version_ns: None,
            file_path: None,
            intent: None,
        })
        .await
        .unwrap();

    let chain = storage
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "adr-chain".to_string(),
            author: None,
        })
        .await
        .unwrap();

    let adr = storage
        .create_adr(AdrInput {
            entity_id: entity.id.clone(),
            chain_id: chain.id.clone(),
            adr_type: AdrType::Feature,
            context: Some("Adding a new feature".to_string()),
            root_cause: None,
            acceptance_criteria: vec!["It works".to_string(), "It's tested".to_string()],
            alternatives: Some(vec![Alternative {
                option: "Alternative approach".to_string(),
                rejected: "Too complex".to_string(),
            }]),
            consequences: Some(vec!["More code to maintain".to_string()]),
        })
        .await
        .unwrap();

    assert!(adr.id.starts_with("adr_"));
    assert_eq!(adr.acceptance_criteria.len(), 2);
    assert_eq!(adr.alternatives.as_ref().unwrap().len(), 1);
    assert_eq!(adr.consequences.as_ref().unwrap().len(), 1);

    // Test proves
    storage
        .create_test_proves(&adr.id, &[(0, "test_it_works".to_string()), (1, "test_it_is_tested".to_string())])
        .await
        .unwrap();

    let proves = storage.get_test_proves(&adr.id).await.unwrap();
    assert_eq!(proves.len(), 2);

    // Delete
    storage.delete_test_proves(&adr.id).await.unwrap();
    assert!(storage.get_test_proves(&adr.id).await.unwrap().is_empty());

    assert!(storage.delete_adr(&adr.id).await.unwrap());
    assert!(storage.get_adr(&adr.id).await.unwrap().is_none());
}

// ================================================================
// Conflict Detection
// ================================================================

#[tokio::test]
async fn test_conflict_detection() {
    let storage = test_storage().await;

    let entity = storage
        .create_entity(EntityInput {
            name: "conflicted".to_string(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            version_ns: None,
            file_path: None,
            intent: None,
        })
        .await
        .unwrap();

    // Chain 1: commits
    let chain1 = storage
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "chain1".to_string(),
            author: None,
        })
        .await
        .unwrap();
    storage.add_chain_entity(&chain1.id, &entity.id).await.unwrap();
    storage
        .update_chain_phase(&chain1.id, ChainPhase::Committed)
        .await
        .unwrap();

    // Chain 2: in-flight, touching same entity
    let chain2 = storage
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "chain2".to_string(),
            author: None,
        })
        .await
        .unwrap();
    storage.add_chain_entity(&chain2.id, &entity.id).await.unwrap();

    // Version conflict: chain2 started before chain1 committed
    let conflicts = storage
        .detect_version_conflicts(&chain2.id, 0) // base_version 0
        .await
        .unwrap();
    assert!(!conflicts.is_empty());

    // Active conflict: chain2 is in-flight and touches same entity
    let _active = storage.detect_active_conflicts(&chain1.id).await.unwrap();
    // chain1 is committed, chain2 is active and shares entity
    // But chain1 is committed, so detect_active_conflicts from chain1's perspective won't find it
    // Check from chain2's perspective: chain1 is COMMITTED, not in active phases
    let active2 = storage.detect_active_conflicts(&chain2.id).await.unwrap();
    // chain1 is COMMITTED, so it shouldn't appear in active conflicts for chain2
    assert!(active2.is_empty());
}
