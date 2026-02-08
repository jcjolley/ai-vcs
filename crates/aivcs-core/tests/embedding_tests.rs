use aivcs_core::embedding::*;
use aivcs_core::model::*;
use aivcs_core::storage::{SqliteStorage, Storage};

async fn setup() -> SqliteStorage {
    SqliteStorage::open_in_memory().await.unwrap()
}

async fn create_entity(db: &SqliteStorage, name: &str, source: Option<&str>) -> Entity {
    db.create_entity(EntityInput {
        name: name.into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: source.map(|s| s.to_string()),
        file_path: None,
        version_ns: None,
        intent: None,
    })
    .await
    .unwrap()
}

// ================================================================
// Embedding Text Construction
// ================================================================

#[tokio::test]
async fn test_embedding_text_with_source() {
    let entity = Entity {
        id: "ent_1".into(),
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("function login(email: string): User {}".into()),
        state: EntityState::Implemented,
        file_path: None,
        version_ns: None,
        intent: None,
        leading_comments: None,
        trailing_comments: None,
        created_at: 0,
        modified_at: 0,
    };

    let text = build_embedding_text(&entity, None);
    assert!(text.contains("function: auth.login"));
    assert!(text.contains("function login(email: string)"));
}

#[tokio::test]
async fn test_embedding_text_with_adr() {
    let entity = Entity {
        id: "ent_1".into(),
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("function login() {}".into()),
        state: EntityState::Implemented,
        file_path: None,
        version_ns: None,
        intent: None,
        leading_comments: None,
        trailing_comments: None,
        created_at: 0,
        modified_at: 0,
    };

    let adr = Adr {
        id: "adr_1".into(),
        entity_id: "ent_1".into(),
        chain_id: "ch_1".into(),
        acceptance_criteria: vec![
            "returns User on valid credentials".into(),
            "throws AuthError on invalid".into(),
        ],
        adr_type: AdrType::Feature,
        context: None,
        alternatives: None,
        consequences: None,
        root_cause: None,
        created_at: 0,
    };

    let text = build_embedding_text(&entity, Some(&adr));
    assert!(text.contains("returns User on valid credentials"));
    assert!(text.contains("throws AuthError on invalid"));
}

// ================================================================
// Embedding Storage
// ================================================================

#[tokio::test]
async fn test_store_and_retrieve_embedding() {
    let db = setup().await;
    let entity = create_entity(&db, "test.func", Some("function test() {}")).await;

    let embedding = vec![0.1, 0.2, 0.3, 0.4, 0.5];
    db.upsert_embedding(&entity.id, &embedding).await.unwrap();

    let retrieved = db.get_embedding(&entity.id).await.unwrap().unwrap();
    assert_eq!(retrieved.len(), 5);
    assert!((retrieved[0] - 0.1).abs() < 1e-6);
    assert!((retrieved[4] - 0.5).abs() < 1e-6);
}

#[tokio::test]
async fn test_upsert_embedding_overwrites() {
    let db = setup().await;
    let entity = create_entity(&db, "test.func", None).await;

    db.upsert_embedding(&entity.id, &[1.0, 2.0, 3.0]).await.unwrap();
    db.upsert_embedding(&entity.id, &[4.0, 5.0, 6.0]).await.unwrap();

    let retrieved = db.get_embedding(&entity.id).await.unwrap().unwrap();
    assert!((retrieved[0] - 4.0).abs() < 1e-6);
}

#[tokio::test]
async fn test_delete_embedding() {
    let db = setup().await;
    let entity = create_entity(&db, "test.func", None).await;

    db.upsert_embedding(&entity.id, &[1.0, 2.0]).await.unwrap();
    assert!(db.get_embedding(&entity.id).await.unwrap().is_some());

    db.delete_embedding(&entity.id).await.unwrap();
    assert!(db.get_embedding(&entity.id).await.unwrap().is_none());
}

#[tokio::test]
async fn test_count_embeddings() {
    let db = setup().await;
    let e1 = create_entity(&db, "a.func", None).await;
    let e2 = create_entity(&db, "b.func", None).await;

    assert_eq!(db.count_embeddings().await.unwrap(), 0);

    db.upsert_embedding(&e1.id, &[1.0]).await.unwrap();
    assert_eq!(db.count_embeddings().await.unwrap(), 1);

    db.upsert_embedding(&e2.id, &[2.0]).await.unwrap();
    assert_eq!(db.count_embeddings().await.unwrap(), 2);
}

// ================================================================
// Semantic Search (with MockEmbedding)
// ================================================================

#[tokio::test]
async fn test_semantic_search_returns_results() {
    let db = setup().await;
    let backend = MockEmbedding::new(32);
    let search = SemanticSearch::new(&db, &backend);

    // Create entities with different topics
    let login = create_entity(&db, "auth.login", Some("function login(email: string): User {}")).await;
    let logout = create_entity(&db, "auth.logout", Some("function logout(): void {}")).await;
    let add = create_entity(&db, "math.add", Some("function add(a: number, b: number): number {}")).await;

    // Store embeddings
    let login_text = build_embedding_text(&login, None);
    let logout_text = build_embedding_text(&logout, None);
    let add_text = build_embedding_text(&add, None);

    search.store_embedding(&login.id, &login_text).await.unwrap();
    search.store_embedding(&logout.id, &logout_text).await.unwrap();
    search.store_embedding(&add.id, &add_text).await.unwrap();

    // Search for auth-related entities
    let results = search.search("authentication login", 10).await.unwrap();

    assert!(!results.is_empty());
    assert!(results.len() <= 3);

    // All results should have a score
    for r in &results {
        assert!(r.score.is_finite());
    }
}

#[tokio::test]
async fn test_semantic_search_limit() {
    let db = setup().await;
    let backend = MockEmbedding::new(32);
    let search = SemanticSearch::new(&db, &backend);

    // Create many entities
    for i in 0..10 {
        let name = format!("entity_{}", i);
        let e = create_entity(&db, &name, Some(&format!("function e{}() {{}}", i))).await;
        let text = build_embedding_text(&e, None);
        search.store_embedding(&e.id, &text).await.unwrap();
    }

    let results = search.search("entity", 3).await.unwrap();
    assert_eq!(results.len(), 3);
}

#[tokio::test]
async fn test_semantic_search_empty_database() {
    let db = setup().await;
    let backend = MockEmbedding::new(32);
    let search = SemanticSearch::new(&db, &backend);

    let results = search.search("anything", 10).await.unwrap();
    assert!(results.is_empty());
}

#[tokio::test]
async fn test_semantic_search_dimension_mismatch() {
    let db = setup().await;
    let backend = MockEmbedding::new(32);
    let search = SemanticSearch::new(&db, &backend);

    // Try searching with wrong dimension
    let bad_vec = vec![1.0; 64]; // 64 != 32
    let err = search.search_by_vector(&bad_vec, 10).await.unwrap_err();

    match err {
        aivcs_core::error::AivcsError::EmbeddingDimension { expected, got } => {
            assert_eq!(expected, 32);
            assert_eq!(got, 64);
        }
        _ => panic!("expected EmbeddingDimension error"),
    }
}

// ================================================================
// Batch Operations
// ================================================================

#[tokio::test]
async fn test_store_embeddings_batch() {
    let db = setup().await;
    let backend = MockEmbedding::new(32);
    let search = SemanticSearch::new(&db, &backend);

    let e1 = create_entity(&db, "a.func", Some("function a() {}")).await;
    let e2 = create_entity(&db, "b.func", Some("function b() {}")).await;
    let e3 = create_entity(&db, "c.func", Some("function c() {}")).await;

    let t1 = build_embedding_text(&e1, None);
    let t2 = build_embedding_text(&e2, None);
    let t3 = build_embedding_text(&e3, None);

    search
        .store_embeddings_batch(&[
            (&e1.id, &t1),
            (&e2.id, &t2),
            (&e3.id, &t3),
        ])
        .await
        .unwrap();

    assert_eq!(db.count_embeddings().await.unwrap(), 3);
}

// ================================================================
// Mock Embedding Properties
// ================================================================

#[tokio::test]
async fn test_mock_embedding_deterministic() {
    let backend = MockEmbedding::new(64);

    let v1 = backend.generate("hello world").unwrap();
    let v2 = backend.generate("hello world").unwrap();

    assert_eq!(v1, v2); // Same input → same output
}

#[tokio::test]
async fn test_mock_embedding_normalized() {
    let backend = MockEmbedding::new(64);

    let v = backend.generate("test text").unwrap();
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();

    assert!((norm - 1.0).abs() < 1e-5); // Should be unit vector
}

#[tokio::test]
async fn test_mock_embedding_dimension() {
    let backend = MockEmbedding::new(384);
    assert_eq!(backend.dimension(), 384);

    let v = backend.generate("test").unwrap();
    assert_eq!(v.len(), 384);
}
