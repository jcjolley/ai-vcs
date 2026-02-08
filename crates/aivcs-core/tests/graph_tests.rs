use aivcs_core::graph::*;
use aivcs_core::model::*;
use aivcs_core::parser::TypeScriptParser;
use aivcs_core::storage::{SqliteStorage, Storage};

async fn setup() -> SqliteStorage {
    SqliteStorage::open_in_memory().await.unwrap()
}

async fn create_entity(db: &SqliteStorage, name: &str, kind: EntityKind) -> Entity {
    db.create_entity(EntityInput {
        name: name.into(),
        kind,
        parent_id: None,
        source: None,
        file_path: None,
        version_ns: None,
        intent: None,
    })
    .await
    .unwrap()
}

async fn link(db: &SqliteStorage, from: &str, to: &str, rel_type: RelationshipType) {
    db.create_relationship(&Relationship {
        from_id: from.into(),
        to_id: to.into(),
        rel_type,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();
}

// ================================================================
// Graph Traversal
// ================================================================

#[tokio::test]
async fn test_traverse_outgoing() {
    let db = setup().await;
    let a = create_entity(&db, "a", EntityKind::Function).await;
    let b = create_entity(&db, "b", EntityKind::Function).await;
    let c = create_entity(&db, "c", EntityKind::Function).await;

    link(&db, &a.id, &b.id, RelationshipType::Calls).await;
    link(&db, &b.id, &c.id, RelationshipType::Calls).await;

    let graph = GraphTraversal::new(&db);
    let results = graph
        .traverse(&a.id, TraversalDirection::Outgoing, 3, None)
        .await
        .unwrap();

    assert_eq!(results.len(), 2);
    assert_eq!(results[0].entity_name, "b");
    assert_eq!(results[0].depth, 1);
    assert_eq!(results[1].entity_name, "c");
    assert_eq!(results[1].depth, 2);
}

#[tokio::test]
async fn test_traverse_incoming() {
    let db = setup().await;
    let a = create_entity(&db, "a", EntityKind::Function).await;
    let b = create_entity(&db, "b", EntityKind::Function).await;
    let c = create_entity(&db, "c", EntityKind::Function).await;

    link(&db, &a.id, &c.id, RelationshipType::Calls).await;
    link(&db, &b.id, &c.id, RelationshipType::Calls).await;

    let graph = GraphTraversal::new(&db);
    let results = graph
        .traverse(&c.id, TraversalDirection::Incoming, 1, None)
        .await
        .unwrap();

    assert_eq!(results.len(), 2);
    let names: Vec<_> = results.iter().map(|r| r.entity_name.as_str()).collect();
    assert!(names.contains(&"a"));
    assert!(names.contains(&"b"));
}

#[tokio::test]
async fn test_traverse_depth_limit() {
    let db = setup().await;
    let a = create_entity(&db, "a", EntityKind::Function).await;
    let b = create_entity(&db, "b", EntityKind::Function).await;
    let c = create_entity(&db, "c", EntityKind::Function).await;

    link(&db, &a.id, &b.id, RelationshipType::Calls).await;
    link(&db, &b.id, &c.id, RelationshipType::Calls).await;

    let graph = GraphTraversal::new(&db);
    let results = graph
        .traverse(&a.id, TraversalDirection::Outgoing, 1, None)
        .await
        .unwrap();

    assert_eq!(results.len(), 1); // Only b, not c
    assert_eq!(results[0].entity_name, "b");
}

#[tokio::test]
async fn test_traverse_filter_by_type() {
    let db = setup().await;
    let a = create_entity(&db, "a", EntityKind::Function).await;
    let b = create_entity(&db, "b", EntityKind::Function).await;
    let c = create_entity(&db, "c", EntityKind::Test).await;

    link(&db, &a.id, &b.id, RelationshipType::Calls).await;
    link(&db, &a.id, &c.id, RelationshipType::TestedBy).await;

    let graph = GraphTraversal::new(&db);

    // Only follow Calls edges
    let results = graph
        .traverse(
            &a.id,
            TraversalDirection::Outgoing,
            3,
            Some(&[RelationshipType::Calls]),
        )
        .await
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].entity_name, "b");
}

#[tokio::test]
async fn test_traverse_no_cycles() {
    let db = setup().await;
    let a = create_entity(&db, "a", EntityKind::Function).await;
    let b = create_entity(&db, "b", EntityKind::Function).await;

    link(&db, &a.id, &b.id, RelationshipType::Calls).await;
    link(&db, &b.id, &a.id, RelationshipType::Calls).await; // cycle

    let graph = GraphTraversal::new(&db);
    let results = graph
        .traverse(&a.id, TraversalDirection::Outgoing, 10, None)
        .await
        .unwrap();

    // Should visit b once, not loop
    assert_eq!(results.len(), 1);
}

// ================================================================
// Data Flow Queries
// ================================================================

#[tokio::test]
async fn test_entity_data_flow() {
    let db = setup().await;
    let func = create_entity(&db, "login", EntityKind::Function).await;
    let string_type = db
        .create_type_node(TypeNodeInput {
            id: "string".into(),
            kind: TypeKind::Primitive,
            language: None,
            defined_by: None,
            package: None,
            version: None,
        })
        .await
        .unwrap();
    let user_type = db
        .create_type_node(TypeNodeInput {
            id: "User".into(),
            kind: TypeKind::Defined,
            language: Some("typescript".into()),
            defined_by: None,
            package: None,
            version: None,
        })
        .await
        .unwrap();
    let err_type = db
        .create_type_node(TypeNodeInput {
            id: "AuthError".into(),
            kind: TypeKind::Defined,
            language: Some("typescript".into()),
            defined_by: None,
            package: None,
            version: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: string_type.id.clone(),
        rel_type: RelationshipType::Consumes,
        ordinal: 0,
        metadata: Some(serde_json::json!({"param": "email"})),
    })
    .await
    .unwrap();
    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: user_type.id.clone(),
        rel_type: RelationshipType::Produces,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();
    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: err_type.id.clone(),
        rel_type: RelationshipType::Throws,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    let graph = GraphTraversal::new(&db);
    let (consumes, produces, throws) = graph.entity_data_flow(&func.id).await.unwrap();

    assert_eq!(consumes.len(), 1);
    assert_eq!(produces.len(), 1);
    assert_eq!(throws.len(), 1);
    assert_eq!(consumes[0].to_id, "string");
    assert_eq!(produces[0].to_id, "User");
    assert_eq!(throws[0].to_id, "AuthError");
}

#[tokio::test]
async fn test_callers_of() {
    let db = setup().await;
    let login = create_entity(&db, "login", EntityKind::Function).await;
    let handler = create_entity(&db, "handler", EntityKind::Function).await;
    let middleware = create_entity(&db, "middleware", EntityKind::Function).await;

    link(&db, &handler.id, &login.id, RelationshipType::Calls).await;
    link(&db, &middleware.id, &login.id, RelationshipType::Calls).await;

    let graph = GraphTraversal::new(&db);
    let callers = graph.callers_of(&login.id).await.unwrap();

    assert_eq!(callers.len(), 2);
}

// ================================================================
// WhatIf Analysis
// ================================================================

#[tokio::test]
async fn test_whatif_no_changes() {
    let db = setup().await;
    let func = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login(email: string): boolean { return true; }".into()),
            file_path: Some("src/auth.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    // Add consumes relationship matching current signature
    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: "string".into(),
        rel_type: RelationshipType::Consumes,
        ordinal: 0,
        metadata: Some(serde_json::json!({"param": "email"})),
    })
    .await
    .unwrap();
    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: "boolean".into(),
        rel_type: RelationshipType::Produces,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    let analysis = WhatIfAnalysis::new(&db);
    let parser = TypeScriptParser;

    // Same signature — no changes
    let result = analysis
        .analyze(
            &func.id,
            "function login(email: string): boolean { return false; }",
            &parser,
            true,
            3,
        )
        .await
        .unwrap();

    assert!(result.contract_changes.is_empty());
    assert_eq!(result.metrics.breaking_count, 0);
    assert_eq!(result.metrics.risk, "low");
}

#[tokio::test]
async fn test_whatif_breaking_param_added() {
    let db = setup().await;
    let func = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login(email: string): boolean { return true; }".into()),
            file_path: Some("src/auth.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: "string".into(),
        rel_type: RelationshipType::Consumes,
        ordinal: 0,
        metadata: Some(serde_json::json!({"param": "email"})),
    })
    .await
    .unwrap();
    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: "boolean".into(),
        rel_type: RelationshipType::Produces,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    // Add a caller to see affected entities
    let caller = create_entity(&db, "handler", EntityKind::Function).await;
    link(&db, &caller.id, &func.id, RelationshipType::Calls).await;

    let analysis = WhatIfAnalysis::new(&db);
    let parser = TypeScriptParser;

    // Add required parameter — breaking
    let result = analysis
        .analyze(
            &func.id,
            "function login(email: string, password: string): boolean { return true; }",
            &parser,
            true,
            3,
        )
        .await
        .unwrap();

    assert!(!result.contract_changes.is_empty());
    let added = result
        .contract_changes
        .iter()
        .find(|c| c.change_type == "consumes_added");
    assert!(added.is_some());
    assert!(added.unwrap().breaking);

    assert_eq!(result.affected_entities.len(), 1);
    assert_eq!(result.affected_entities[0].name, "handler");
    assert!(result.metrics.risk_score > 0.0);
}

#[tokio::test]
async fn test_whatif_return_type_changed() {
    let db = setup().await;
    let func = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login(): boolean { return true; }".into()),
            file_path: Some("src/auth.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    db.create_relationship(&Relationship {
        from_id: func.id.clone(),
        to_id: "boolean".into(),
        rel_type: RelationshipType::Produces,
        ordinal: 0,
        metadata: None,
    })
    .await
    .unwrap();

    let analysis = WhatIfAnalysis::new(&db);
    let parser = TypeScriptParser;

    let result = analysis
        .analyze(
            &func.id,
            "function login(): string { return 'ok'; }",
            &parser,
            true,
            3,
        )
        .await
        .unwrap();

    let produces_change = result
        .contract_changes
        .iter()
        .find(|c| c.change_type == "produces_changed");
    assert!(produces_change.is_some());
    assert!(produces_change.unwrap().breaking);
}
