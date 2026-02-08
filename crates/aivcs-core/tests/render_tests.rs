use aivcs_core::model::*;
use aivcs_core::render::*;
use aivcs_core::storage::SqliteStorage;

fn setup() -> SqliteStorage {
    SqliteStorage::open_in_memory().unwrap()
}

fn create_entity_with_source(
    db: &SqliteStorage,
    name: &str,
    source: &str,
    file_path: &str,
) -> Entity {
    let e = db
        .create_entity(EntityInput {
            name: name.into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some(source.into()),
            file_path: Some(file_path.into()),
            version_ns: None,
            intent: None,
        })
        .unwrap();
    // Transition to IMPLEMENTED
    db.update_entity(
        &e.id,
        EntityUpdate {
            state: Some(EntityState::Implemented),
            ..Default::default()
        },
    )
    .unwrap()
}

// ================================================================
// TypeScript Renderer
// ================================================================

#[test]
fn test_typescript_render_single_entity() {
    let renderer = TypeScriptRenderer;
    let entity = Entity {
        id: "ent_1".into(),
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("export function login(email: string): User {\n  return new User();\n}".into()),
        state: EntityState::Implemented,
        file_path: None,
        version_ns: None,
        intent: None,
        leading_comments: None,
        trailing_comments: None,
        created_at: 0,
        modified_at: 0,
    };

    let content = renderer.render(None, &[&entity], &[]).unwrap();
    assert!(content.contains("export function login"));
    assert!(content.ends_with('\n'));
}

#[test]
fn test_typescript_render_full_file() {
    let renderer = TypeScriptRenderer;

    let login = Entity {
        id: "ent_1".into(),
        name: "auth.login".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("export function login(email: string): User {\n  return new User();\n}".into()),
        state: EntityState::Implemented,
        file_path: None,
        version_ns: None,
        intent: None,
        leading_comments: Some("/** Authenticate a user by email */".into()),
        trailing_comments: None,
        created_at: 0,
        modified_at: 0,
    };

    let logout = Entity {
        id: "ent_2".into(),
        name: "auth.logout".into(),
        kind: EntityKind::Function,
        parent_id: None,
        source: Some("export function logout(): void {\n  // clear session\n}".into()),
        state: EntityState::Implemented,
        file_path: None,
        version_ns: None,
        intent: None,
        leading_comments: None,
        trailing_comments: None,
        created_at: 0,
        modified_at: 0,
    };

    let imports = vec![ImportStatement {
        source: "./models".into(),
        names: vec!["User".into()],
        is_default: false,
    }];

    let content = renderer
        .render(
            Some("// AI-VCS generated file"),
            &[&login, &logout],
            &imports,
        )
        .unwrap();

    // Verify structure: preamble → imports → entities
    let lines: Vec<&str> = content.lines().collect();
    let preamble_idx = lines.iter().position(|l| l.contains("AI-VCS")).unwrap();
    let import_idx = lines.iter().position(|l| l.contains("import")).unwrap();
    let login_idx = lines
        .iter()
        .position(|l| l.contains("function login"))
        .unwrap();
    let logout_idx = lines
        .iter()
        .position(|l| l.contains("function logout"))
        .unwrap();

    assert!(preamble_idx < import_idx);
    assert!(import_idx < login_idx);
    assert!(login_idx < logout_idx);
}

// ================================================================
// Snapshot Manager
// ================================================================

#[test]
fn test_render_file_creates_snapshot() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "auth.login",
        "export function login(): void {}",
        "src/auth.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    let snapshot = mgr
        .render_file("src/auth.ts", &renderer, None, &[])
        .unwrap();

    assert_eq!(snapshot.file_path, "src/auth.ts");
    assert!(snapshot.content.contains("export function login"));
    assert!(!snapshot.hash.is_empty());
    assert_eq!(snapshot.state, FileState::SnapshotOnly);
    assert!(snapshot.generated);

    // Verify stored in DB
    let stored = db.get_file_snapshot("src/auth.ts").unwrap().unwrap();
    assert_eq!(stored.hash, snapshot.hash);
}

#[test]
fn test_materialize_writes_to_disk() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "auth.login",
        "export function login(): void {}",
        "src/auth.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    // Render (snapshot only)
    mgr.render_file("src/auth.ts", &renderer, None, &[])
        .unwrap();

    // File should not exist yet
    assert!(!tmp.path().join("src/auth.ts").exists());

    // Materialize
    mgr.materialize("src/auth.ts").unwrap();

    // File should exist now
    let content = std::fs::read_to_string(tmp.path().join("src/auth.ts")).unwrap();
    assert!(content.contains("export function login"));

    // State should be updated
    let snapshot = db.get_file_snapshot("src/auth.ts").unwrap().unwrap();
    assert_eq!(snapshot.state, FileState::Materialized);
    assert!(snapshot.materialized_at.is_some());
}

#[test]
fn test_materialize_creates_directories() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "deep.nested.func",
        "export function func(): void {}",
        "src/deep/nested/module.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    mgr.render_file("src/deep/nested/module.ts", &renderer, None, &[])
        .unwrap();
    mgr.materialize("src/deep/nested/module.ts").unwrap();

    assert!(tmp.path().join("src/deep/nested/module.ts").exists());
}

// ================================================================
// Drift Detection
// ================================================================

#[test]
fn test_drift_clean() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "auth.login",
        "export function login(): void {}",
        "src/auth.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    mgr.render_file("src/auth.ts", &renderer, None, &[])
        .unwrap();
    mgr.materialize("src/auth.ts").unwrap();

    let drift = mgr.check_drift("src/auth.ts").unwrap();
    assert_eq!(drift.status, DriftStatus::Clean);
}

#[test]
fn test_drift_detected() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "auth.login",
        "export function login(): void {}",
        "src/auth.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    mgr.render_file("src/auth.ts", &renderer, None, &[])
        .unwrap();
    mgr.materialize("src/auth.ts").unwrap();

    // Modify file externally
    std::fs::write(
        tmp.path().join("src/auth.ts"),
        "// Modified externally\nexport function login(): void { /* changed */ }",
    )
    .unwrap();

    let drift = mgr.check_drift("src/auth.ts").unwrap();
    assert_eq!(drift.status, DriftStatus::Drifted);
    assert_ne!(drift.snapshot_hash, drift.disk_hash.unwrap());

    // DB should be updated
    let snapshot = db.get_file_snapshot("src/auth.ts").unwrap().unwrap();
    assert_eq!(snapshot.state, FileState::Drifted);
}

#[test]
fn test_drift_missing_file() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "auth.login",
        "export function login(): void {}",
        "src/auth.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    mgr.render_file("src/auth.ts", &renderer, None, &[])
        .unwrap();
    mgr.materialize("src/auth.ts").unwrap();

    // Delete the file
    std::fs::remove_file(tmp.path().join("src/auth.ts")).unwrap();

    let drift = mgr.check_drift("src/auth.ts").unwrap();
    assert_eq!(drift.status, DriftStatus::Missing);
}

#[test]
fn test_drift_untracked_file() {
    let db = setup();
    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    // Create a file on disk but no snapshot
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/untracked.ts"), "// hello").unwrap();

    let drift = mgr.check_drift("src/untracked.ts").unwrap();
    assert_eq!(drift.status, DriftStatus::Untracked);
}

#[test]
fn test_materialize_all() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(
        &db,
        "auth.login",
        "export function login(): void {}",
        "src/auth.ts",
    );
    create_entity_with_source(
        &db,
        "math.add",
        "export function add(a: number, b: number): number { return a + b; }",
        "src/math.ts",
    );

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    mgr.render_file("src/auth.ts", &renderer, None, &[])
        .unwrap();
    mgr.render_file("src/math.ts", &renderer, None, &[])
        .unwrap();

    let materialized = mgr.materialize_all().unwrap();
    assert_eq!(materialized.len(), 2);
    assert!(tmp.path().join("src/auth.ts").exists());
    assert!(tmp.path().join("src/math.ts").exists());
}

// ================================================================
// File Snapshot Storage
// ================================================================

#[test]
fn test_list_file_snapshots_by_state() {
    let db = setup();
    let renderer = TypeScriptRenderer;

    create_entity_with_source(&db, "a.func", "function a() {}", "src/a.ts");
    create_entity_with_source(&db, "b.func", "function b() {}", "src/b.ts");

    let tmp = tempfile::tempdir().unwrap();
    let mgr = SnapshotManager::new(&db, tmp.path());

    mgr.render_file("src/a.ts", &renderer, None, &[]).unwrap();
    mgr.render_file("src/b.ts", &renderer, None, &[]).unwrap();

    // Both should be snapshot_only
    let snapshots = db
        .list_file_snapshots(Some(FileState::SnapshotOnly))
        .unwrap();
    assert_eq!(snapshots.len(), 2);

    // Materialize one
    mgr.materialize("src/a.ts").unwrap();

    let snapshot_only = db
        .list_file_snapshots(Some(FileState::SnapshotOnly))
        .unwrap();
    assert_eq!(snapshot_only.len(), 1);

    let materialized = db
        .list_file_snapshots(Some(FileState::Materialized))
        .unwrap();
    assert_eq!(materialized.len(), 1);
}

#[test]
fn test_get_entities_for_file() {
    let db = setup();

    create_entity_with_source(&db, "auth.login", "function login() {}", "src/auth.ts");
    create_entity_with_source(&db, "auth.logout", "function logout() {}", "src/auth.ts");
    create_entity_with_source(&db, "math.add", "function add() {}", "src/math.ts");

    let auth_entities = db.get_entities_for_file("src/auth.ts").unwrap();
    assert_eq!(auth_entities.len(), 2);

    let math_entities = db.get_entities_for_file("src/math.ts").unwrap();
    assert_eq!(math_entities.len(), 1);
}

#[test]
fn test_get_entity_file_paths() {
    let db = setup();

    create_entity_with_source(&db, "a", "function a() {}", "src/a.ts");
    create_entity_with_source(&db, "b", "function b() {}", "src/b.ts");
    create_entity_with_source(&db, "c", "function c() {}", "src/a.ts"); // same file as a

    let paths = db.get_entity_file_paths().unwrap();
    assert_eq!(paths.len(), 2);
    assert!(paths.contains(&"src/a.ts".to_string()));
    assert!(paths.contains(&"src/b.ts".to_string()));
}
