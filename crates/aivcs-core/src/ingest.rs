use std::path::Path;

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::parser::LanguageParser;
use crate::render::SnapshotManager;
use crate::storage::SqliteStorage;

/// Result of ingesting a file.
#[derive(Debug, Clone)]
pub struct IngestResult {
    pub file_path: String,
    pub chain_id: String,
    pub matched_entities: Vec<IngestMatch>,
    pub new_entities: Vec<String>,
    pub updated_entities: Vec<String>,
}

/// A match between a parsed entity and an existing graph entity.
#[derive(Debug, Clone)]
pub struct IngestMatch {
    pub parsed_name: String,
    pub entity_id: String,
    pub entity_name: String,
    pub source_changed: bool,
}

/// Ingest a file from disk into the entity graph.
///
/// This parses the file, matches parsed entities against the graph by name/kind,
/// creates an auto-generated ingest chain, and updates the graph.
pub fn ingest_file(
    storage: &SqliteStorage,
    project_root: &Path,
    file_path: &str,
    parser: &dyn LanguageParser,
    force: bool,
) -> Result<IngestResult> {
    let full_path = project_root.join(file_path);
    if !full_path.exists() {
        return Err(AivcsError::ValidationFailed(format!(
            "file not found: {}",
            file_path
        )));
    }

    let source = std::fs::read_to_string(&full_path)?;
    let parse_result = parser.parse(&source, Path::new(file_path))?;

    // Create ingest chain (propagation type, auto-generated)
    let chain = storage.create_chain(ChainInput {
        chain_type: ChainType::Propagation,
        name: format!("ingest:{}", file_path),
    })?;

    // Transition to IMPLEMENT phase (propagation chains skip DEFINE/SPECIFY)
    let chain = storage.update_chain_phase(&chain.id, ChainPhase::Implement)?;

    let mut matched = Vec::new();
    let mut new_entities = Vec::new();
    let mut updated_entities = Vec::new();

    for parsed in &parse_result.entities {
        // Try to match by name
        let existing = storage.get_entity_by_name(&parsed.name, None)?;

        match existing {
            Some(entity) => {
                // Existing entity — check if source changed or state needs updating
                let source_changed = entity.source.as_deref() != Some(&parsed.source);
                let state_needs_update = force && entity.state != EntityState::Implemented;

                if source_changed || state_needs_update {
                    let mut update = EntityUpdate::default();

                    if source_changed {
                        update.source = Some(Some(parsed.source.clone()));
                        update.file_path = Some(Some(file_path.to_string()));
                    }

                    if state_needs_update {
                        update.state = Some(EntityState::Implemented);
                    }

                    storage.update_entity(&entity.id, update)?;
                    updated_entities.push(entity.name.clone());
                }

                // Track entity in chain
                let _ = storage.add_chain_entity(&chain.id, &entity.id);

                matched.push(IngestMatch {
                    parsed_name: parsed.name.clone(),
                    entity_id: entity.id.clone(),
                    entity_name: entity.name.clone(),
                    source_changed,
                });
            }
            None => {
                // New entity — create it (DEFINED by default, IMPLEMENTED if --force)
                let new_entity = storage.create_entity(EntityInput {
                    name: parsed.name.clone(),
                    kind: parsed.kind.clone(),
                    parent_id: None,
                    source: Some(parsed.source.clone()),
                    file_path: Some(file_path.to_string()),
                    version_ns: None,
                })?;

                // If force, transition to IMPLEMENTED
                if force {
                    storage.update_entity(
                        &new_entity.id,
                        EntityUpdate {
                            state: Some(EntityState::Implemented),
                            ..Default::default()
                        },
                    )?;
                }

                let _ = storage.add_chain_entity(&chain.id, &new_entity.id);
                new_entities.push(parsed.name.clone());
            }
        }
    }

    // Commit the ingest chain
    let _ = storage.update_chain_phase(&chain.id, ChainPhase::Committed);

    // Resolve drift: re-render and update snapshot hash
    resolve_drift(storage, project_root, file_path)?;

    Ok(IngestResult {
        file_path: file_path.to_string(),
        chain_id: chain.id,
        matched_entities: matched,
        new_entities,
        updated_entities,
    })
}

/// Resolve drift for a file by re-rendering and updating the snapshot.
fn resolve_drift(
    storage: &SqliteStorage,
    project_root: &Path,
    file_path: &str,
) -> Result<()> {
    let full_path = project_root.join(file_path);
    if !full_path.exists() {
        return Ok(());
    }

    // Read actual disk content and update snapshot hash
    let disk_content = std::fs::read_to_string(&full_path)?;
    let hash = crate::render::snapshot::hash_content(&disk_content);
    let now = chrono::Utc::now().timestamp_millis();

    // Upsert a snapshot reflecting the current disk state
    let snapshot = FileSnapshot {
        file_path: file_path.to_string(),
        content: disk_content,
        hash,
        preamble: None,
        state: FileState::Materialized,
        generated: false, // Not generated — ingested from disk
        rendered_at: now,
        materialized_at: Some(now),
    };
    storage.upsert_file_snapshot(&snapshot)?;

    Ok(())
}

/// Pre-commit drift check: returns list of drifted files.
/// Used by commit pipeline to block commits when files are out of sync.
pub fn check_pre_commit_drift(
    storage: &SqliteStorage,
    project_root: &Path,
) -> Result<Vec<String>> {
    let mgr = SnapshotManager::new(storage, project_root);
    let results = mgr.check_all_drift()?;

    let drifted: Vec<String> = results
        .iter()
        .filter(|d| d.status == crate::render::DriftStatus::Drifted)
        .map(|d| d.file_path.clone())
        .collect();

    Ok(drifted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::TypeScriptParser;
    use crate::render::TypeScriptRenderer;

    fn setup() -> SqliteStorage {
        SqliteStorage::open_in_memory().unwrap()
    }

    #[test]
    fn test_ingest_new_entities() {
        let db = setup();
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Write a TS file to disk
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).unwrap();
        assert_eq!(result.new_entities.len(), 1);
        assert!(result.new_entities[0].contains("add"));
        assert_eq!(result.matched_entities.len(), 0);

        // Entity should be DEFINED (low confidence) since no --force
        let entity = db.get_entity_by_name(&result.new_entities[0], None).unwrap().unwrap();
        assert_eq!(entity.state, EntityState::Defined);
    }

    #[test]
    fn test_ingest_new_entities_force() {
        let db = setup();
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, true).unwrap();
        assert_eq!(result.new_entities.len(), 1);

        // Entity should be IMPLEMENTED with --force
        let entity = db.get_entity_by_name(&result.new_entities[0], None).unwrap().unwrap();
        assert_eq!(entity.state, EntityState::Implemented);
    }

    #[test]
    fn test_ingest_updates_existing_entity() {
        let db = setup();
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Create existing entity
        let existing = db
            .create_entity(EntityInput {
                name: "math.add".into(),
                kind: EntityKind::Function,
                parent_id: None,
                source: Some("function add() {}".into()),
                file_path: Some("src/math.ts".into()),
                version_ns: None,
            })
            .unwrap();
        db.update_entity(
            &existing.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .unwrap();

        // Write updated file
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).unwrap();
        assert_eq!(result.updated_entities.len(), 1);
        assert_eq!(result.matched_entities.len(), 1);
        assert!(result.matched_entities[0].source_changed);
    }

    #[test]
    fn test_ingest_resolves_drift() {
        let db = setup();
        let parser = TypeScriptParser;
        let renderer = TypeScriptRenderer;
        let tmp = tempfile::tempdir().unwrap();

        // Create entity and render/materialize
        let entity = db
            .create_entity(EntityInput {
                name: "math.add".into(),
                kind: EntityKind::Function,
                parent_id: None,
                source: Some("function add() {}".into()),
                file_path: Some("src/math.ts".into()),
                version_ns: None,
            })
            .unwrap();
        db.update_entity(
            &entity.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .unwrap();

        let mgr = SnapshotManager::new(&db, tmp.path());
        mgr.render_file("src/math.ts", &renderer, None, &[]).unwrap();
        mgr.materialize("src/math.ts").unwrap();

        // Modify file externally
        std::fs::write(
            tmp.path().join("src/math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        // Verify drift exists
        let drift = mgr.check_drift("src/math.ts").unwrap();
        assert_eq!(drift.status, crate::render::DriftStatus::Drifted);

        // Ingest should resolve drift
        ingest_file(&db, tmp.path(), "src/math.ts", &parser, true).unwrap();

        // Snapshot should now match disk
        let snapshot = db.get_file_snapshot("src/math.ts").unwrap().unwrap();
        assert_eq!(snapshot.state, FileState::Materialized);
    }

    #[test]
    fn test_pre_commit_drift_check_clean() {
        let db = setup();
        let tmp = tempfile::tempdir().unwrap();
        let drifted = check_pre_commit_drift(&db, tmp.path()).unwrap();
        assert!(drifted.is_empty());
    }
}
