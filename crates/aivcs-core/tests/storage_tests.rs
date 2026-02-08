use aivcs_core::error::AivcsError;
use aivcs_core::model::*;
use aivcs_core::storage::{SqliteStorage, Storage};

async fn setup() -> SqliteStorage {
    SqliteStorage::open_in_memory().await.expect("failed to open in-memory db")
}

// ================================================================
// Entity CRUD
// ================================================================

#[tokio::test]
async fn test_create_and_get_entity() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login() {}".into()),
            file_path: Some("src/auth/login.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    assert!(entity.id.starts_with("ent_"));
    assert_eq!(entity.name, "auth.login");
    assert_eq!(entity.kind, EntityKind::Function);
    assert_eq!(entity.state, EntityState::Defined);
    assert_eq!(entity.source.as_deref(), Some("function login() {}"));
    assert_eq!(entity.file_path.as_deref(), Some("src/auth/login.ts"));

    let fetched = db.get_entity(&entity.id).await.unwrap().unwrap();
    assert_eq!(fetched.id, entity.id);
    assert_eq!(fetched.name, entity.name);
}

#[tokio::test]
async fn test_get_entity_by_name() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let found = db.get_entity_by_name("auth.login", None).await.unwrap().unwrap();
    assert_eq!(found.id, entity.id);

    let not_found = db.get_entity_by_name("nonexistent", None).await.unwrap();
    assert!(not_found.is_none());
}

#[tokio::test]
async fn test_duplicate_entity_name_rejected() {
    let db = setup().await;
    db.create_entity(EntityInput {
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: None,
        file_path: None,
        version_ns: None,
        intent: None,
    })
    .await
    .unwrap();

    let result = db.create_entity(EntityInput {
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: None,
        file_path: None,
        version_ns: None,
        intent: None,
    }).await;

    assert!(matches!(result, Err(AivcsError::DuplicateEntityName(_))));
}

#[tokio::test]
async fn test_versioned_entities_allowed() {
    let db = setup().await;
    db.create_entity(EntityInput {
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: None,
        file_path: None,
        version_ns: Some("v1".into()),
        intent: None,
    })
    .await
    .unwrap();

    // Same name, different version — should succeed
    let v2 = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: Some("v2".into()),
            intent: None,
        })
        .await
        .unwrap();

    assert_eq!(v2.version_ns.as_deref(), Some("v2"));
}

#[tokio::test]
async fn test_update_entity_basic() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let updated = db
        .update_entity(
            &entity.id,
            EntityUpdate {
                source: Some(Some("function login() { return true; }".into())),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(
        updated.source.as_deref(),
        Some("function login() { return true; }")
    );
    assert!(updated.modified_at >= entity.modified_at);
}

#[tokio::test]
async fn test_update_entity_rename_tracks_history() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let updated = db.update_entity(
        &entity.id,
        EntityUpdate {
            name: Some("auth.authenticate".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(updated.name, "auth.authenticate");

    // Previous name tracking is internal — verify rename succeeded via public API
    let fetched = db.get_entity(&entity.id).await.unwrap().unwrap();
    assert_eq!(fetched.name, "auth.authenticate");
}

#[tokio::test]
async fn test_delete_entity() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    assert!(db.delete_entity(&entity.id).await.unwrap());
    assert!(db.get_entity(&entity.id).await.unwrap().is_none());
    assert!(!db.delete_entity(&entity.id).await.unwrap()); // second delete returns false
}

#[tokio::test]
async fn test_list_entities_with_filters() {
    let db = setup().await;
    db.create_entity(EntityInput {
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("fn login()".into()),
        file_path: None,
        version_ns: None,
        intent: None,
    })
    .await
    .unwrap();
    db.create_entity(EntityInput {
        name: "User".into(),
        kind: EntityKind::Type,
        parent_id: None,
        source: None,
        file_path: None,
        version_ns: None,
        intent: None,
    })
    .await
    .unwrap();
    db.create_entity(EntityInput {
        name: "auth.test_login".into(),
        kind: EntityKind::Test,
        parent_id: None,
        source: None,
        file_path: None,
        version_ns: None,
        intent: None,
    })
    .await
    .unwrap();

    let all = db.list_entities(None, None, None).await.unwrap();
    assert_eq!(all.len(), 3);

    let functions = db.list_entities(Some(EntityKind::Function), None, None).await.unwrap();
    assert_eq!(functions.len(), 1);
    assert_eq!(functions[0].name, "auth.login");

    let types = db.list_entities(Some(EntityKind::Type), None, None).await.unwrap();
    assert_eq!(types.len(), 1);
    assert_eq!(types[0].name, "User");
}

// ================================================================
// Entity State Machine
// ================================================================

#[tokio::test]
async fn test_entity_state_transitions_valid() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    assert_eq!(entity.state, EntityState::Defined);

    // DEFINED → SPECIFIED
    let e = db
        .update_entity(
            &entity.id,
            EntityUpdate {
                state: Some(EntityState::Specified),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(e.state, EntityState::Specified);

    // SPECIFIED → IMPLEMENTED
    let e = db
        .update_entity(
            &entity.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(e.state, EntityState::Implemented);

    // IMPLEMENTED → DEPRECATED
    let e = db
        .update_entity(
            &entity.id,
            EntityUpdate {
                state: Some(EntityState::Deprecated),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(e.state, EntityState::Deprecated);
}

#[tokio::test]
async fn test_entity_state_transition_invalid() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    // DEFINED → FAILING is not allowed
    let result = db.update_entity(
        &entity.id,
        EntityUpdate {
            state: Some(EntityState::Failing),
            ..Default::default()
        },
    ).await;
    assert!(matches!(
        result,
        Err(AivcsError::InvalidEntityTransition { .. })
    ));
}

#[tokio::test]
async fn test_deprecated_is_terminal() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.update_entity(
        &entity.id,
        EntityUpdate {
            state: Some(EntityState::Deprecated),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Can't transition out of DEPRECATED
    let result = db.update_entity(
        &entity.id,
        EntityUpdate {
            state: Some(EntityState::Implemented),
            ..Default::default()
        },
    ).await;
    assert!(matches!(
        result,
        Err(AivcsError::InvalidEntityTransition { .. })
    ));
}

// ================================================================
// Parent-child entities
// ================================================================

#[tokio::test]
async fn test_parent_child_entities() {
    let db = setup().await;
    let parent = db
        .create_entity(EntityInput {
            name: "auth".into(),
            kind: EntityKind::Module,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let child = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: Some(parent.id.clone()),
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    assert_eq!(child.parent_id.as_deref(), Some(parent.id.as_str()));

    let children = db
        .list_entities(None, None, Some(&parent.id))
        .await
        .unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].id, child.id);
}

// ================================================================
// Relationship CRUD
// ================================================================

#[tokio::test]
async fn test_create_and_query_relationships() {
    let db = setup().await;
    let caller = db
        .create_entity(EntityInput {
            name: "auth.handler".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let callee = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: caller.id.clone(),
        to_id: callee.id.clone(),
        rel_type: RelationshipType::Calls,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    let outgoing = db.get_relationships_from(&caller.id).await.unwrap();
    assert_eq!(outgoing.len(), 1);
    assert_eq!(outgoing[0].to_id, callee.id);
    assert_eq!(outgoing[0].rel_type, RelationshipType::Calls);

    let incoming = db.get_relationships_to(&callee.id).await.unwrap();
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0].from_id, caller.id);
}

#[tokio::test]
async fn test_relationship_with_metadata() {
    let db = setup().await;
    let e1 = db
        .create_entity(EntityInput {
            name: "foo".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let e2 = db
        .create_entity(EntityInput {
            name: "bar".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let metadata = serde_json::json!({"certainty": "high", "source": "parser"});
    db.create_relationship(&Relationship {
        from_id: e1.id.clone(),
        to_id: e2.id.clone(),
        rel_type: RelationshipType::Calls,
        ordinal: 0,
        metadata: Some(metadata.clone()),
    })
    .await
    .unwrap();

    let rels = db.get_relationships_from(&e1.id).await.unwrap();
    assert_eq!(rels[0].metadata.as_ref().unwrap()["certainty"], "high");
}

#[tokio::test]
async fn test_relationship_ordinals() {
    let db = setup().await;
    let func = db
        .create_entity(EntityInput {
            name: "process".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let string_type = db
        .create_type_node(TypeNodeInput {
            id: "String".into(),
            kind: TypeKind::Primitive,
            language: None,
            defined_by: None,
            package: None,
            version: None,
        })
        .await
        .unwrap();

    // Two consumes→String edges with different ordinals (param 0 and param 1)
    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: string_type.id.clone(),
        rel_type: RelationshipType::Consumes,
        ordinal: 0,
        metadata: Some(serde_json::json!({"param": "name"})),
    })
    .await
    .unwrap();

    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: string_type.id.clone(),
        rel_type: RelationshipType::Consumes,
        ordinal: 1,
        metadata: Some(serde_json::json!({"param": "email"})),
    })
    .await
    .unwrap();

    let rels = db.get_relationships_from(&func.id).await.unwrap();
    assert_eq!(rels.len(), 2);
    assert_eq!(rels[0].ordinal, 0);
    assert_eq!(rels[1].ordinal, 1);
}

#[tokio::test]
async fn test_delete_relationship() {
    let db = setup().await;
    let e1 = db
        .create_entity(EntityInput {
            name: "a".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let e2 = db
        .create_entity(EntityInput {
            name: "b".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: e1.id.clone(),
        to_id: e2.id.clone(),
        rel_type: RelationshipType::Calls,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    assert!(db
        .delete_relationship(&e1.id, &e2.id, RelationshipType::Calls, 0)
        .await
        .unwrap());
    assert!(db.get_relationships_from(&e1.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn test_cascade_delete_relationships() {
    let db = setup().await;
    let e1 = db
        .create_entity(EntityInput {
            name: "a".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let e2 = db
        .create_entity(EntityInput {
            name: "b".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: e1.id.clone(),
        to_id: e2.id.clone(),
        rel_type: RelationshipType::Calls,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    let deleted = db.delete_relationships_for(&e1.id).await.unwrap();
    assert_eq!(deleted, 1);
    assert!(db.get_relationships_from(&e1.id).await.unwrap().is_empty());
    assert!(db.get_relationships_to(&e2.id).await.unwrap().is_empty());
}

// ================================================================
// TypeNode CRUD
// ================================================================

#[tokio::test]
async fn test_create_and_get_type_node() {
    let db = setup().await;
    let t = db
        .create_type_node(TypeNodeInput {
            id: "ts:User".into(),
            kind: TypeKind::Defined,
            language: Some("typescript".into()),
            defined_by: None,
            package: None,
            version: None,
        })
        .await
        .unwrap();

    assert_eq!(t.id, "ts:User");
    assert_eq!(t.kind, TypeKind::Defined);
    assert_eq!(t.language.as_deref(), Some("typescript"));

    let fetched = db.get_type_node("ts:User").await.unwrap().unwrap();
    assert_eq!(fetched.id, t.id);
}

#[tokio::test]
async fn test_type_node_linked_to_entity() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "User".into(),
            kind: EntityKind::Type,
            parent_id: None,
            source: Some("interface User { name: string }".into()),
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    let t = db
        .create_type_node(TypeNodeInput {
            id: "ts:User".into(),
            kind: TypeKind::Defined,
            language: Some("typescript".into()),
            defined_by: Some(entity.id.clone()),
            package: None,
            version: None,
        })
        .await
        .unwrap();

    assert_eq!(t.defined_by.as_deref(), Some(entity.id.as_str()));
}

#[tokio::test]
async fn test_delete_type_node() {
    let db = setup().await;
    db.create_type_node(TypeNodeInput {
        id: "String".into(),
        kind: TypeKind::Primitive,
        language: None,
        defined_by: None,
        package: None,
        version: None,
    })
    .await
    .unwrap();

    assert!(db.delete_type_node("String").await.unwrap());
    assert!(db.get_type_node("String").await.unwrap().is_none());
}

// ================================================================
// Chain CRUD
// ================================================================

#[tokio::test]
async fn test_create_transaction_chain() {
    let db = setup().await;
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "Add login feature".into(),
            author: None,
        })
        .await
        .unwrap();

    assert!(chain.id.starts_with("ch_"));
    assert_eq!(chain.chain_type, ChainType::Transaction);
    assert_eq!(chain.phase, ChainPhase::Define); // transactions start in DEFINE
    assert_eq!(chain.base_version, 0);
    assert!(chain.committed_at.is_none());
}

#[tokio::test]
async fn test_create_exploration_chain() {
    let db = setup().await;
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "Exploring auth refactor".into(),
            author: None,
        })
        .await
        .unwrap();

    assert_eq!(chain.chain_type, ChainType::Exploration);
    assert_eq!(chain.phase, ChainPhase::Implement); // explorations start in IMPLEMENT
}

#[tokio::test]
async fn test_create_propagation_chain() {
    let db = setup().await;
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Propagation,
            name: "Ingest src/auth".into(),
            author: None,
        })
        .await
        .unwrap();

    assert_eq!(chain.chain_type, ChainType::Propagation);
    assert_eq!(chain.phase, ChainPhase::Implement); // propagations start in IMPLEMENT
}

#[tokio::test]
async fn test_chain_phase_transitions() {
    let db = setup().await;
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "Test chain".into(),
            author: None,
        })
        .await
        .unwrap();

    // DEFINE → SPECIFY
    let c = db
        .update_chain_phase(&chain.id, ChainPhase::Specify)
        .await
        .unwrap();
    assert_eq!(c.phase, ChainPhase::Specify);

    // SPECIFY → IMPLEMENT
    let c = db
        .update_chain_phase(&chain.id, ChainPhase::Implement)
        .await
        .unwrap();
    assert_eq!(c.phase, ChainPhase::Implement);

    // IMPLEMENT → COMMITTED
    let c = db
        .update_chain_phase(&chain.id, ChainPhase::Committed)
        .await
        .unwrap();
    assert_eq!(c.phase, ChainPhase::Committed);
    assert!(c.committed_at.is_some());
    assert_eq!(c.committed_version, Some(1)); // version incremented
}

#[tokio::test]
async fn test_chain_terminal_state_blocks_update() {
    let db = setup().await;
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "Test".into(),
            author: None,
        })
        .await
        .unwrap();

    db.update_chain_phase(&chain.id, ChainPhase::Abandoned)
        .await
        .unwrap();

    let result = db.update_chain_phase(&chain.id, ChainPhase::Implement).await;
    assert!(matches!(result, Err(AivcsError::ChainTerminal(_))));
}

#[tokio::test]
async fn test_chain_entities_tracking() {
    let db = setup().await;
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "Test".into(),
            author: None,
        })
        .await
        .unwrap();

    let e1 = db
        .create_entity(EntityInput {
            name: "foo".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let e2 = db
        .create_entity(EntityInput {
            name: "bar".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.add_chain_entity(&chain.id, &e1.id).await.unwrap();
    db.add_chain_entity(&chain.id, &e2.id).await.unwrap();
    db.add_chain_entity(&chain.id, &e1.id).await.unwrap(); // duplicate should be no-op

    let tracked = db.get_chain_entities(&chain.id).await.unwrap();
    assert_eq!(tracked.len(), 2);
}

#[tokio::test]
async fn test_list_chains_with_filters() {
    let db = setup().await;
    db.create_chain(ChainInput {
        chain_type: ChainType::Transaction,
        name: "TX 1".into(),
        author: None,
    })
    .await
    .unwrap();
    db.create_chain(ChainInput {
        chain_type: ChainType::Exploration,
        name: "EXP 1".into(),
        author: None,
    })
    .await
    .unwrap();
    db.create_chain(ChainInput {
        chain_type: ChainType::Exploration,
        name: "EXP 2".into(),
        author: None,
    })
    .await
    .unwrap();

    let all = db.list_chains(None, None).await.unwrap();
    assert_eq!(all.len(), 3);

    let explorations = db
        .list_chains(Some(ChainType::Exploration), None)
        .await
        .unwrap();
    assert_eq!(explorations.len(), 2);

    let transactions = db
        .list_chains(Some(ChainType::Transaction), None)
        .await
        .unwrap();
    assert_eq!(transactions.len(), 1);
}

// ================================================================
// ADR CRUD
// ================================================================

#[tokio::test]
async fn test_create_and_get_adr() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "Add login".into(),
            author: None,
        })
        .await
        .unwrap();

    let adr = db
        .create_adr(AdrInput {
            entity_id: entity.id.clone(),
            chain_id: chain.id.clone(),
            adr_type: AdrType::Feature,
            acceptance_criteria: vec![
                "User can log in with email/password".into(),
                "Invalid credentials show error".into(),
            ],
            context: Some("Adding authentication to the app".into()),
            alternatives: Some(vec![Alternative {
                option: "OAuth only".into(),
                rejected: "Not all users have OAuth providers".into(),
            }]),
            consequences: Some(vec!["Need to store password hashes".into()]),
            root_cause: None,
        })
        .await
        .unwrap();

    assert!(adr.id.starts_with("adr_"));
    assert_eq!(adr.adr_type, AdrType::Feature);
    assert_eq!(adr.acceptance_criteria.len(), 2);
    assert_eq!(
        adr.acceptance_criteria[0],
        "User can log in with email/password"
    );
    assert_eq!(adr.alternatives.as_ref().unwrap().len(), 1);
    assert_eq!(adr.consequences.as_ref().unwrap().len(), 1);
    assert_eq!(
        adr.context.as_deref(),
        Some("Adding authentication to the app")
    );

    // Re-fetch to verify storage round-trip
    let fetched = db.get_adr(&adr.id).await.unwrap().unwrap();
    assert_eq!(fetched.acceptance_criteria.len(), 2);
    assert_eq!(fetched.alternatives.as_ref().unwrap()[0].option, "OAuth only");
}

#[tokio::test]
async fn test_bugfix_adr_requires_root_cause() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "Fix login".into(),
            author: None,
        })
        .await
        .unwrap();

    let result = db.create_adr(AdrInput {
        entity_id: entity.id.clone(),
        chain_id: chain.id.clone(),
        adr_type: AdrType::Bugfix,
        acceptance_criteria: vec!["Login works".into()],
        context: None,
        alternatives: None,
        consequences: None,
        root_cause: None, // Missing!
    }).await;

    assert!(matches!(result, Err(AivcsError::MissingRootCause)));

    // With root_cause should succeed
    let adr = db
        .create_adr(AdrInput {
            entity_id: entity.id,
            chain_id: chain.id,
            adr_type: AdrType::Bugfix,
            acceptance_criteria: vec!["Login works".into()],
            context: None,
            alternatives: None,
            consequences: None,
            root_cause: Some("Password comparison was case-sensitive".into()),
        })
        .await
        .unwrap();
    assert_eq!(
        adr.root_cause.as_deref(),
        Some("Password comparison was case-sensitive")
    );
}

#[tokio::test]
async fn test_chain_adr_link() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Transaction,
            name: "Add login".into(),
            author: None,
        })
        .await
        .unwrap();
    let adr = db
        .create_adr(AdrInput {
            entity_id: entity.id,
            chain_id: chain.id.clone(),
            adr_type: AdrType::Feature,
            acceptance_criteria: vec!["Works".into()],
            context: None,
            alternatives: None,
            consequences: None,
            root_cause: None,
        })
        .await
        .unwrap();

    db.set_chain_adr(&chain.id, &adr.id).await.unwrap();

    let updated_chain = db.get_chain(&chain.id).await.unwrap().unwrap();
    assert_eq!(updated_chain.adr_id.as_deref(), Some(adr.id.as_str()));
}

// ================================================================
// Entity Snapshot
// ================================================================

#[tokio::test]
async fn test_entity_snapshot_creation() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login() {}".into()),
            file_path: Some("src/auth.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "test".into(),
            author: None,
        })
        .await
        .unwrap();

    let snap = db.create_entity_snapshot(&entity, &chain.id).await.unwrap();
    assert!(snap.id.starts_with("snap_"));
    assert_eq!(snap.entity_id, entity.id);
    assert_eq!(snap.name, "auth.login");
    assert_eq!(snap.source.as_deref(), Some("function login() {}"));

    let snaps = db.get_entity_snapshots(&entity.id).await.unwrap();
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].id, snap.id);
}

#[tokio::test]
async fn test_multiple_snapshots_ordered_by_time() {
    let db = setup().await;
    let entity = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("v1".into()),
            file_path: None,
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "test".into(),
            author: None,
        })
        .await
        .unwrap();

    let _s1 = db.create_entity_snapshot(&entity, &chain.id).await.unwrap();

    // Update entity and take another snapshot
    db.update_entity(
        &entity.id,
        EntityUpdate {
            source: Some(Some("v2".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let updated = db.get_entity(&entity.id).await.unwrap().unwrap();
    let _s2 = db.create_entity_snapshot(&updated, &chain.id).await.unwrap();

    let snaps = db.get_entity_snapshots(&entity.id).await.unwrap();
    assert_eq!(snaps.len(), 2);
    // Most recent first
    assert_eq!(snaps[0].source.as_deref(), Some("v2"));
    assert_eq!(snaps[1].source.as_deref(), Some("v1"));
}

// ================================================================
// Version Counter
// ================================================================

#[tokio::test]
async fn test_version_counter() {
    let db = setup().await;
    assert_eq!(db.get_version().await.unwrap(), 0);

    let v1 = db.increment_version().await.unwrap();
    assert_eq!(v1, 1);

    let v2 = db.increment_version().await.unwrap();
    assert_eq!(v2, 2);

    assert_eq!(db.get_version().await.unwrap(), 2);
}

#[tokio::test]
async fn test_chain_commit_increments_version() {
    let db = setup().await;
    assert_eq!(db.get_version().await.unwrap(), 0);

    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "Test".into(),
            author: None,
        })
        .await
        .unwrap();
    assert_eq!(chain.base_version, 0);

    let committed = db
        .update_chain_phase(&chain.id, ChainPhase::Committed)
        .await
        .unwrap();
    assert_eq!(committed.committed_version, Some(1));
    assert_eq!(db.get_version().await.unwrap(), 1);

    // Second chain should see base_version = 1
    let chain2 = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "Test 2".into(),
            author: None,
        })
        .await
        .unwrap();
    assert_eq!(chain2.base_version, 1);
}

// ================================================================
// Integration: Full workflow
// ================================================================

#[tokio::test]
async fn test_full_exploration_chain_workflow() {
    let db = setup().await;

    // 1. Create an exploration chain
    let chain = db
        .create_chain(ChainInput {
            chain_type: ChainType::Exploration,
            name: "Building auth".into(),
            author: None,
        })
        .await
        .unwrap();
    assert_eq!(chain.phase, ChainPhase::Implement);

    // 2. Create entities within the chain
    let login = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login(email: string, password: string): Promise<User> {}".into()),
            file_path: Some("src/auth/login.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();
    db.add_chain_entity(&chain.id, &login.id).await.unwrap();

    // 3. Snapshot before modification
    db.create_entity_snapshot(&login, &chain.id).await.unwrap();

    // 4. Patch the entity
    let login = db
        .update_entity(
            &login.id,
            EntityUpdate {
                source: Some(Some("function login(email: string, password: string): Promise<User> { return authenticate(email, password); }".into())),
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(login.state, EntityState::Implemented);

    // 5. Add a relationship
    let user_type = db
        .create_type_node(TypeNodeInput {
            id: "ts:User".into(),
            kind: TypeKind::Defined,
            language: Some("typescript".into()),
            defined_by: None,
            package: None,
            version: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: login.id.clone(),
        to_id: user_type.id.clone(),
        rel_type: RelationshipType::Produces,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    // 6. Verify chain tracks the entity
    let tracked = db.get_chain_entities(&chain.id).await.unwrap();
    assert_eq!(tracked.len(), 1);
    assert_eq!(tracked[0], login.id);

    // 7. Check snapshots
    let snaps = db.get_entity_snapshots(&login.id).await.unwrap();
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].source.as_deref(), Some("function login(email: string, password: string): Promise<User> {}"));

    // 8. Commit the chain
    let committed = db
        .update_chain_phase(&chain.id, ChainPhase::Committed)
        .await
        .unwrap();
    assert_eq!(committed.phase, ChainPhase::Committed);
    assert!(committed.committed_at.is_some());
    assert_eq!(committed.committed_version, Some(1));
}
