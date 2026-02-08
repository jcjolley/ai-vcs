use aivcs_core::error::AivcsError;
use aivcs_core::model::*;
use aivcs_core::parser::TypeScriptParser;
use aivcs_core::pipeline::*;
use aivcs_core::storage::{SqliteStorage, Storage};

async fn setup() -> SqliteStorage {
    SqliteStorage::open_in_memory().await.unwrap()
}

// ================================================================
// Full Transaction Pipeline (DEFINE → SPECIFY → IMPLEMENT → COMMIT)
// ================================================================

#[tokio::test]
async fn test_full_transaction_pipeline() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    // 1. BEGIN
    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "Add login function".into(),
            author: None,
        })
        .await
        .unwrap();

    assert_eq!(ctx.chain.phase, ChainPhase::Define);
    assert_eq!(ctx.chain.chain_type, ChainType::Transaction);

    // 2. DEFINE
    let (entity, adr) = pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "auth.login".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Feature,
                context: Some("Adding user authentication".into()),
                acceptance_criteria: vec![
                    "login returns User on valid credentials".into(),
                    "login throws AuthError on invalid credentials".into(),
                ],
                alternatives: None,
                consequences: None,
                root_cause: None,
                file_path: Some("src/auth.ts".into()),
            },
        )
        .await
        .unwrap();

    assert_eq!(entity.name, "auth.login");
    assert_eq!(entity.state, EntityState::Defined);
    assert_eq!(adr.acceptance_criteria.len(), 2);
    assert_eq!(ctx.chain.phase, ChainPhase::Specify);

    // 3. SPECIFY
    pipeline
        .specify(
            &mut ctx,
            SpecifyInput {
                test_proves: vec![
                    "login returns User on valid".into(),
                    "login throws AuthError on invalid".into(),
                ],
            },
        )
        .await
        .unwrap();

    assert_eq!(ctx.chain.phase, ChainPhase::Implement);

    // Verify test_proves were stored
    let proves = db.get_test_proves(&adr.id).await.unwrap();
    assert_eq!(proves.len(), 2);

    // 4. IMPLEMENT
    let updated = pipeline
        .implement(
            &mut ctx,
            ImplementInput {
                source: "function login(email: string, password: string): User { return new User(); }".into(),
                file_path: Some("src/auth.ts".into()),
                skip_tests: true,
            },
            &parser,
        )
        .await
        .unwrap();

    assert_eq!(updated.state, EntityState::Implemented);
    assert!(updated.source.is_some());

    // 5. COMMIT
    let chain = pipeline.commit(&mut ctx).await.unwrap();
    assert_eq!(chain.phase, ChainPhase::Committed);
    assert!(chain.committed_at.is_some());
    assert!(chain.committed_version.is_some());

    // Verify snapshot was created
    let snapshots = db.get_entity_snapshots(&entity.id).await.unwrap();
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].state, EntityState::Implemented);
}

// ================================================================
// Phase Enforcement
// ================================================================

#[tokio::test]
async fn test_define_wrong_phase() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Exploration, // starts in IMPLEMENT
            name: "explore".into(),
            author: None,
        })
        .await
        .unwrap();

    let err = pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "test".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Feature,
                context: None,
                acceptance_criteria: vec!["some criterion".into()],
                alternatives: None,
                consequences: None,
                root_cause: None,
                file_path: None,
            },
        )
        .await
        .unwrap_err();

    match err {
        AivcsError::ChainPhaseInvalid { phase, expected } => {
            assert_eq!(phase, "IMPLEMENT");
            assert_eq!(expected, "DEFINE");
        }
        _ => panic!("expected ChainPhaseInvalid, got {:?}", err),
    }
}

#[tokio::test]
async fn test_specify_wrong_phase() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "test".into(),
            author: None,
        })
        .await
        .unwrap();

    // Try SPECIFY when in DEFINE phase
    let err = pipeline
        .specify(
            &mut ctx,
            SpecifyInput {
                test_proves: vec!["some prove that is long enough".into()],
            },
        )
        .await
        .unwrap_err();

    match err {
        AivcsError::ChainPhaseInvalid { phase, expected } => {
            assert_eq!(phase, "DEFINE");
            assert_eq!(expected, "SPECIFY");
        }
        _ => panic!("expected ChainPhaseInvalid"),
    }
}

#[tokio::test]
async fn test_commit_wrong_phase() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "test".into(),
            author: None,
        })
        .await
        .unwrap();

    let err = pipeline.commit(&mut ctx).await.unwrap_err();

    match err {
        AivcsError::ChainPhaseInvalid { phase, expected } => {
            assert_eq!(phase, "DEFINE");
            assert_eq!(expected, "IMPLEMENT");
        }
        _ => panic!("expected ChainPhaseInvalid"),
    }
}

// ================================================================
// Rollback
// ================================================================

#[tokio::test]
async fn test_rollback_undoes_all_changes() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "will rollback".into(),
            author: None,
        })
        .await
        .unwrap();

    // DEFINE creates an entity + ADR
    let (entity, _adr) = pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "auth.login".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Feature,
                context: None,
                acceptance_criteria: vec!["login works correctly with valid input".into()],
                alternatives: None,
                consequences: None,
                root_cause: None,
                file_path: None,
            },
        )
        .await
        .unwrap();

    // Entity should exist
    assert!(db.get_entity(&entity.id).await.unwrap().is_some());

    // Rollback
    pipeline.rollback(&mut ctx).await.unwrap();

    // Entity should be deleted
    assert!(db.get_entity(&entity.id).await.unwrap().is_none());

    // Chain should be ABANDONED
    let chain = db.get_chain(&ctx.chain.id).await.unwrap().unwrap();
    assert_eq!(chain.phase, ChainPhase::Abandoned);
}

#[tokio::test]
async fn test_rollback_restores_existing_entity() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    // Pre-create an entity
    let original = db
        .create_entity(EntityInput {
            name: "auth.login".into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some("function login() { return null; }".into()),
            file_path: Some("src/auth.ts".into()),
            version_ns: None,
            intent: None,
        })
        .await
        .unwrap();

    // Update to IMPLEMENTED so we can transition back if needed
    let original = db
        .update_entity(
            &original.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    // Start a transaction that modifies this entity
    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Exploration,
            name: "modify login".into(),
            author: None,
        })
        .await
        .unwrap();

    // Exploration implement
    let parser = TypeScriptParser;
    let updated = pipeline
        .exploration_implement(
            &mut ctx,
            "auth.login",
            EntityKind::Function,
            "function login(email: string): User { return new User(); }",
            Some("src/auth.ts"),
            &parser,
        )
        .await
        .unwrap();

    assert!(updated.source.unwrap().contains("email: string"));

    // Rollback
    pipeline.rollback(&mut ctx).await.unwrap();

    // Entity should be restored to original state
    let restored = db.get_entity(&original.id).await.unwrap().unwrap();
    assert_eq!(restored.source.as_deref(), Some("function login() { return null; }"));
}

// ================================================================
// Exploration Chain
// ================================================================

#[tokio::test]
async fn test_exploration_chain_skips_ceremony() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    let mut ctx = pipeline.begin_exploration("quick test").await.unwrap();
    assert_eq!(ctx.chain.phase, ChainPhase::Implement);
    assert_eq!(ctx.chain.chain_type, ChainType::Exploration);

    // Can go straight to implement
    let entity = pipeline
        .exploration_implement(
            &mut ctx,
            "utils.add",
            EntityKind::Function,
            "function add(a: number, b: number): number { return a + b; }",
            Some("src/utils.ts"),
            &parser,
        )
        .await
        .unwrap();

    assert_eq!(entity.state, EntityState::Implemented);

    // Can commit directly
    let chain = pipeline.commit(&mut ctx).await.unwrap();
    assert_eq!(chain.phase, ChainPhase::Committed);
}

// ================================================================
// Conflict Detection
// ================================================================

#[tokio::test]
async fn test_conflict_stale_base() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    // Chain A: create and commit an entity
    let mut ctx_a = pipeline.begin_exploration("chain A").await.unwrap();
    pipeline
        .exploration_implement(
            &mut ctx_a,
            "shared.func",
            EntityKind::Function,
            "function func(): void {}",
            Some("src/shared.ts"),
            &parser,
        )
        .await
        .unwrap();
    pipeline.commit(&mut ctx_a).await.unwrap();

    // Chain B: started BEFORE chain A committed but with same entity
    // Simulate by creating chain B with base_version = 0 (before A's commit)
    let mut ctx_b = pipeline.begin_exploration("chain B").await.unwrap();

    // Manually set base_version back to simulate starting before A committed
    db.update_chain_base_version(&ctx_b.chain.id, 0).await.unwrap();
    ctx_b.chain.base_version = 0;

    // B touches the same entity
    let entity = db.get_entity_by_name("shared.func", None).await.unwrap().unwrap();
    ctx_b.original_entities.insert(entity.id.clone(), entity.clone());
    db.add_chain_entity(&ctx_b.chain.id, &entity.id).await.unwrap();

    // Update the entity through B
    db.update_entity(
        &entity.id,
        EntityUpdate {
            source: Some(Some("function func(): string { return 'hello'; }".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Try to commit B — should detect conflict
    let err = pipeline.commit(&mut ctx_b).await.unwrap_err();
    match err {
        AivcsError::ChainConflict { conflicting } => {
            assert!(conflicting.contains(&entity.id));
        }
        _ => panic!("expected ChainConflict, got {:?}", err),
    }

    // Chain should be BLOCKED
    assert_eq!(ctx_b.chain.phase, ChainPhase::Blocked);
}

#[tokio::test]
async fn test_conflict_active_overlap() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    // Chain A: start and implement (but don't commit)
    let mut ctx_a = pipeline.begin_exploration("chain A").await.unwrap();
    pipeline
        .exploration_implement(
            &mut ctx_a,
            "shared.func",
            EntityKind::Function,
            "function func(): void {}",
            Some("src/shared.ts"),
            &parser,
        )
        .await
        .unwrap();
    // A is still in IMPLEMENT phase

    // Chain B: also touches the same entity
    let mut ctx_b = pipeline.begin_exploration("chain B").await.unwrap();
    let entity = db.get_entity_by_name("shared.func", None).await.unwrap().unwrap();
    db.add_chain_entity(&ctx_b.chain.id, &entity.id).await.unwrap();
    ctx_b.original_entities.insert(entity.id.clone(), entity.clone());

    // Update entity through B
    db.update_entity(
        &entity.id,
        EntityUpdate {
            source: Some(Some("function func(): string { return 'b'; }".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Try to commit B — should detect active overlap with A
    let err = pipeline.commit(&mut ctx_b).await.unwrap_err();
    match err {
        AivcsError::ChainConflict { conflicting } => {
            assert!(conflicting.contains(&entity.id));
        }
        _ => panic!("expected ChainConflict, got {:?}", err),
    }
}

// ================================================================
// Rebase
// ================================================================

#[tokio::test]
async fn test_rebase_after_conflict() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    // Chain A: create and commit
    let mut ctx_a = pipeline.begin_exploration("chain A").await.unwrap();
    pipeline
        .exploration_implement(
            &mut ctx_a,
            "shared.func",
            EntityKind::Function,
            "function func(): void {}",
            Some("src/shared.ts"),
            &parser,
        )
        .await
        .unwrap();
    pipeline.commit(&mut ctx_a).await.unwrap();

    // Chain B: started before A committed
    let mut ctx_b = pipeline.begin_exploration("chain B").await.unwrap();
    db.update_chain_base_version(&ctx_b.chain.id, 0).await.unwrap();
    ctx_b.chain.base_version = 0;

    let entity = db.get_entity_by_name("shared.func", None).await.unwrap().unwrap();
    db.add_chain_entity(&ctx_b.chain.id, &entity.id).await.unwrap();
    ctx_b.original_entities.insert(entity.id.clone(), entity.clone());

    db.update_entity(
        &entity.id,
        EntityUpdate {
            source: Some(Some("function func(): string { return 'b'; }".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Commit fails — gets BLOCKED
    let _ = pipeline.commit(&mut ctx_b).await;
    assert_eq!(ctx_b.chain.phase, ChainPhase::Blocked);

    // Rebase
    pipeline.rebase(&mut ctx_b).await.unwrap();
    assert_eq!(ctx_b.chain.phase, ChainPhase::Implement);

    // Now base_version is updated, should be able to commit
    let chain = pipeline.commit(&mut ctx_b).await.unwrap();
    assert_eq!(chain.phase, ChainPhase::Committed);
}

// ================================================================
// Savepoints
// ================================================================

#[tokio::test]
async fn test_savepoint_partial_rollback() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    let mut ctx = pipeline.begin_exploration("savepoint test").await.unwrap();

    // Create first entity
    pipeline
        .exploration_implement(
            &mut ctx,
            "utils.add",
            EntityKind::Function,
            "function add(a: number, b: number): number { return a + b; }",
            Some("src/utils.ts"),
            &parser,
        )
        .await
        .unwrap();

    // Take a savepoint
    let savepoint = CommitPipeline::create_savepoint(&ctx);

    // Create second entity
    pipeline
        .exploration_implement(
            &mut ctx,
            "utils.subtract",
            EntityKind::Function,
            "function subtract(a: number, b: number): number { return a - b; }",
            Some("src/utils.ts"),
            &parser,
        )
        .await
        .unwrap();

    // Both entities should exist
    assert!(db.get_entity_by_name("utils.add", None).await.unwrap().is_some());
    assert!(db
        .get_entity_by_name("utils.subtract", None)
        .await
        .unwrap()
        .is_some());

    // Rollback to savepoint — should remove only subtract
    pipeline
        .rollback_to_savepoint(&mut ctx, &savepoint)
        .await
        .unwrap();

    assert!(db.get_entity_by_name("utils.add", None).await.unwrap().is_some());
    assert!(db
        .get_entity_by_name("utils.subtract", None)
        .await
        .unwrap()
        .is_none());
}

// ================================================================
// ADR Validation
// ================================================================

#[tokio::test]
async fn test_bugfix_requires_root_cause() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "fix bug".into(),
            author: None,
        })
        .await
        .unwrap();

    let err = pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "auth.login".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Bugfix,
                context: None,
                acceptance_criteria: vec!["fix the login bug properly".into()],
                alternatives: None,
                consequences: None,
                root_cause: None, // Missing!
                file_path: None,
            },
        )
        .await
        .unwrap_err();

    match err {
        AivcsError::MissingRootCause => {}
        _ => panic!("expected MissingRootCause, got {:?}", err),
    }
}

#[tokio::test]
async fn test_empty_acceptance_criteria() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "bad define".into(),
            author: None,
        })
        .await
        .unwrap();

    let err = pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "auth.login".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Feature,
                context: None,
                acceptance_criteria: vec![], // Empty!
                alternatives: None,
                consequences: None,
                root_cause: None,
                file_path: None,
            },
        )
        .await
        .unwrap_err();

    match err {
        AivcsError::AdrValidation { errors } => {
            assert!(errors[0].contains("acceptance_criteria"));
        }
        _ => panic!("expected AdrValidation, got {:?}", err),
    }
}

// ================================================================
// Test Proves Validation
// ================================================================

#[tokio::test]
async fn test_specify_with_invalid_proves() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "test proves".into(),
            author: None,
        })
        .await
        .unwrap();

    pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "auth.login".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Feature,
                context: None,
                acceptance_criteria: vec![
                    "login returns User on valid credentials".into(),
                    "login throws AuthError on invalid credentials".into(),
                ],
                alternatives: None,
                consequences: None,
                root_cause: None,
                file_path: None,
            },
        )
        .await
        .unwrap();

    // Only cover one AC — should fail
    let err = pipeline
        .specify(
            &mut ctx,
            SpecifyInput {
                test_proves: vec!["login returns User on valid".into()],
            },
        )
        .await
        .unwrap_err();

    match err {
        AivcsError::TestProvesCoverage { uncovered } => {
            assert_eq!(uncovered, vec![1]);
        }
        _ => panic!("expected TestProvesCoverage, got {:?}", err),
    }
}

// ================================================================
// Version Counter
// ================================================================

#[tokio::test]
async fn test_version_increments_on_commit() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);
    let parser = TypeScriptParser;

    let v0 = db.get_version().await.unwrap();
    assert_eq!(v0, 0);

    // Commit chain A
    let mut ctx_a = pipeline.begin_exploration("A").await.unwrap();
    pipeline
        .exploration_implement(
            &mut ctx_a,
            "a.func",
            EntityKind::Function,
            "function afunc(): void {}",
            Some("src/a.ts"),
            &parser,
        )
        .await
        .unwrap();
    let chain_a = pipeline.commit(&mut ctx_a).await.unwrap();
    assert_eq!(chain_a.committed_version, Some(1));
    assert_eq!(db.get_version().await.unwrap(), 1);

    // Commit chain B
    let mut ctx_b = pipeline.begin_exploration("B").await.unwrap();
    pipeline
        .exploration_implement(
            &mut ctx_b,
            "b.func",
            EntityKind::Function,
            "function bfunc(): void {}",
            Some("src/b.ts"),
            &parser,
        )
        .await
        .unwrap();
    let chain_b = pipeline.commit(&mut ctx_b).await.unwrap();
    assert_eq!(chain_b.committed_version, Some(2));
    assert_eq!(db.get_version().await.unwrap(), 2);
}

// ================================================================
// Existing Entity Reuse
// ================================================================

#[tokio::test]
async fn test_define_reuses_existing_entity() {
    let db = setup().await;
    let pipeline = CommitPipeline::new(&db);

    // Pre-create entity
    let existing = db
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

    let mut ctx = pipeline
        .begin(BeginInput {
            chain_type: ChainType::Transaction,
            name: "modify login".into(),
            author: None,
        })
        .await
        .unwrap();

    let (entity, _adr) = pipeline
        .define(
            &mut ctx,
            DefineInput {
                entity_name: "auth.login".into(),
                entity_kind: EntityKind::Function,
                adr_type: AdrType::Refactor,
                context: None,
                acceptance_criteria: vec!["auth.login is properly refactored".into()],
                alternatives: None,
                consequences: None,
                root_cause: None,
                file_path: None,
            },
        )
        .await
        .unwrap();

    // Should be the same entity, not a new one
    assert_eq!(entity.id, existing.id);

    // Original should be tracked for rollback
    assert!(ctx.original_entities.contains_key(&existing.id));
}
