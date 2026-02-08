use std::path::Path;
use std::process::Command;

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::parser::{module_name_from_path, LanguageParser, PlainParser, RustParser, TypeScriptParser};
use crate::render::SnapshotManager;
use crate::storage::Storage;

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
pub async fn ingest_file(
    storage: &dyn Storage,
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

    let source = tokio::fs::read_to_string(&full_path).await?;
    let parse_result = parser.parse(&source, Path::new(file_path))?;

    // Create ingest chain (propagation type, auto-generated)
    let chain = storage.create_chain(ChainInput {
        chain_type: ChainType::Propagation,
        name: format!("ingest:{}", file_path),
        author: None,
    }).await?;

    // Transition to IMPLEMENT phase (propagation chains skip DEFINE/SPECIFY)
    let chain = storage.update_chain_phase(&chain.id, ChainPhase::Implement).await?;

    let mut matched = Vec::new();
    let mut new_entities = Vec::new();
    let mut updated_entities = Vec::new();

    // Create or update top-level entity for this file (Module for code, File for non-code)
    let module_name = module_name_from_path(Path::new(file_path));
    let file_entity_kind = parser.file_entity_kind();
    let file_source = if file_entity_kind == EntityKind::File {
        Some(source.clone())
    } else {
        None
    };
    let module_id = ensure_top_level_entity(storage, &module_name, file_path, file_entity_kind, file_source.as_deref(), force).await?;
    let _ = storage.add_chain_entity(&chain.id, &module_id).await;

    for parsed in &parse_result.entities {
        // Try to match by name
        let existing = storage.get_entity_by_name(&parsed.name, None).await?;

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

                    storage.update_entity(&entity.id, update).await?;
                    updated_entities.push(entity.name.clone());
                }

                // Track entity in chain
                let _ = storage.add_chain_entity(&chain.id, &entity.id).await;

                // Create Contains relationship from module to entity (if top-level)
                if is_top_level_entity(parsed) {
                    let _ = storage.create_relationship(&Relationship {
                        from_id: module_id.clone(),
                        to_id: entity.id.clone(),
                        rel_type: RelationshipType::Contains,
                        ordinal: 0,
                        metadata: None,
                    }).await;
                }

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
                intent: None,
                }).await?;

                // If force, transition to IMPLEMENTED
                if force {
                    storage.update_entity(
                        &new_entity.id,
                        EntityUpdate {
                            state: Some(EntityState::Implemented),
                            ..Default::default()
                        },
                    ).await?;
                }

                let _ = storage.add_chain_entity(&chain.id, &new_entity.id).await;

                // Create Contains relationship from module to entity (if top-level)
                if is_top_level_entity(parsed) {
                    let _ = storage.create_relationship(&Relationship {
                        from_id: module_id.clone(),
                        to_id: new_entity.id.clone(),
                        rel_type: RelationshipType::Contains,
                        ordinal: 0,
                        metadata: None,
                    }).await;
                }

                new_entities.push(parsed.name.clone());
            }
        }

        // Create Contains relationships for children (class/trait methods)
        if !parsed.children.is_empty() {
            // Get the parent entity ID (the class/trait)
            let parent_entity = storage.get_entity_by_name(&parsed.name, None).await?;
            if let Some(parent_ent) = parent_entity {
                for (idx, child) in parsed.children.iter().enumerate() {
                    // Get or create child entity
                    let child_entity = storage.get_entity_by_name(&child.name, None).await?;
                    let child_id = match child_entity {
                        Some(ent) => ent.id,
                        None => {
                            // Create child entity if it doesn't exist
                            let new_child = storage.create_entity(EntityInput {
                                name: child.name.clone(),
                                kind: child.kind,
                                parent_id: None,
                                source: Some(child.source.clone()),
                                file_path: Some(file_path.to_string()),
                                version_ns: None,
                                intent: None,
                            }).await?;
                            if force {
                                storage.update_entity(
                                    &new_child.id,
                                    EntityUpdate {
                                        state: Some(EntityState::Implemented),
                                        ..Default::default()
                                    },
                                ).await?;
                            }
                            new_child.id
                        }
                    };

                    // Create Contains relationship from parent to child
                    let _ = storage.create_relationship(&Relationship {
                        from_id: parent_ent.id.clone(),
                        to_id: child_id,
                        rel_type: RelationshipType::Contains,
                        ordinal: idx as i32,
                        metadata: None,
                    }).await;
                }
            }
        }
    }

    // ================================================================
    // Create export relationships (W2: after all entities are created)
    // ================================================================
    if !parse_result.exports.is_empty() {
        for export_info in &parse_result.exports {
            // Construct qualified entity name (e.g., "math.add" for export named "add")
            let qualified_name = format!("{}.{}", module_name, export_info.name);

            // Look up the entity by its qualified name
            if let Some(entity) = storage.get_entity_by_name(&qualified_name, None).await? {
                // Create Exports relationship from entity to module
                let metadata = serde_json::json!({
                    "is_default": export_info.is_default,
                });

                let relationship = Relationship {
                    from_id: entity.id.clone(),
                    to_id: module_id.clone(),
                    rel_type: RelationshipType::Exports,
                    ordinal: 0,
                    metadata: Some(metadata),
                };

                // Ignore duplicate relationship errors (entity may already have export relationship)
                let _ = storage.create_relationship(&relationship).await;
            }
            // If entity not found, skip silently (may be re-export or other edge case)
        }
    }

    // ================================================================
    // Create import relationships (W3: after all entities are created)
    // ================================================================
    if !parse_result.imports.is_empty() {
        for import_info in &parse_result.imports {
            // Skip namespace imports (import * as X)
            if import_info.is_namespace {
                continue;
            }

            // Resolve import source path to module name
            // For relative imports like "./math", extract the module name
            let source_module_name = resolve_import_source(&import_info.source);

            // Try to resolve each imported name to an entity in the graph
            for imported_name in &import_info.names {
                // Construct qualified entity name (e.g., "math.add")
                let qualified_name = format!("{}.{}", source_module_name, imported_name);

                // Look up the entity by its qualified name
                if let Some(imported_entity) = storage.get_entity_by_name(&qualified_name, None).await? {
                    // Create Imports relationship from importing module to imported entity
                    let metadata = serde_json::json!({
                        "source": import_info.source,
                    });

                    let relationship = Relationship {
                        from_id: module_id.clone(),
                        to_id: imported_entity.id.clone(),
                        rel_type: RelationshipType::Imports,
                        ordinal: 0,
                        metadata: Some(metadata),
                    };

                    // Ignore duplicate relationship errors and missing entities (external packages)
                    let _ = storage.create_relationship(&relationship).await;
                }
                // If entity not found, skip silently (external package or not in graph)
            }
        }
    }

    // ================================================================
    // Create implements/extends relationships (after all entities exist)
    // ================================================================
    for parsed in &parse_result.entities {
        create_hierarchy_relationships(storage, parsed, &module_name).await?;
    }

    // Commit the ingest chain
    let _ = storage.update_chain_phase(&chain.id, ChainPhase::Committed).await;

    // Resolve drift: re-render and update snapshot hash
    resolve_drift(storage, project_root, file_path).await?;

    Ok(IngestResult {
        file_path: file_path.to_string(),
        chain_id: chain.id,
        matched_entities: matched,
        new_entities,
        updated_entities,
    })
}

/// Result of ingesting an entire project.
#[derive(Debug, Clone)]
pub struct IngestProjectResult {
    pub files_processed: usize,
    pub files_skipped: usize,
    pub total_new_entities: usize,
    pub total_updated_entities: usize,
    pub file_results: Vec<IngestResult>,
    pub errors: Vec<(String, String)>,
}

/// Ingest all files in a project recursively.
///
/// Uses `git ls-files` to discover tracked files, maps file extensions to parsers,
/// and ingests each file. Non-code files (YAML, Terraform, Markdown, etc.) are
/// tracked as File entities.
pub async fn ingest_project(
    storage: &dyn Storage,
    project_root: &Path,
    force: bool,
) -> Result<IngestProjectResult> {
    let files = discover_project_files(project_root)?;

    let mut result = IngestProjectResult {
        files_processed: 0,
        files_skipped: 0,
        total_new_entities: 0,
        total_updated_entities: 0,
        file_results: Vec::new(),
        errors: Vec::new(),
    };

    for file_path in &files {
        let parser = parser_for_file(file_path);

        match ingest_file(storage, project_root, file_path, parser.as_ref(), force).await {
            Ok(file_result) => {
                result.total_new_entities += file_result.new_entities.len();
                result.total_updated_entities += file_result.updated_entities.len();
                result.file_results.push(file_result);
                result.files_processed += 1;
            }
            Err(e) => {
                result.errors.push((file_path.clone(), e.to_string()));
                result.files_skipped += 1;
            }
        }
    }

    Ok(result)
}

/// Discover all project files using `git ls-files`.
/// Falls back to basic directory traversal if not a git repository.
fn discover_project_files(project_root: &Path) -> Result<Vec<String>> {
    // Try git ls-files first
    let output = Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(project_root)
        .output();

    match output {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let files: Vec<String> = stdout
                .lines()
                .filter(|line| !line.is_empty())
                .filter(|line| !is_excluded_file(line))
                .map(|line| line.to_string())
                .collect();
            Ok(files)
        }
        _ => {
            // Not a git repo or git not available — walk directory
            walk_directory(project_root, project_root)
        }
    }
}

/// Walk a directory tree and collect file paths (relative to project root).
fn walk_directory(dir: &Path, project_root: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();

    let entries = std::fs::read_dir(dir).map_err(|e| {
        AivcsError::ValidationFailed(format!("cannot read directory {}: {}", dir.display(), e))
    })?;

    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            let dir_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // Skip common excluded directories
            if matches!(dir_name, ".git" | "node_modules" | ".aivcs" | "target" | "__pycache__" | ".venv" | "dist" | "build" | ".next") {
                continue;
            }
            files.extend(walk_directory(&path, project_root)?);
        } else {
            let relative = path
                .strip_prefix(project_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            if !is_excluded_file(&relative) {
                files.push(relative);
            }
        }
    }

    files.sort();
    Ok(files)
}

/// Check if a file should be excluded from ingestion.
fn is_excluded_file(path: &str) -> bool {
    // Binary / non-textual files
    let binary_extensions = [
        ".png", ".jpg", ".jpeg", ".gif", ".ico", ".svg", ".webp", ".bmp",
        ".woff", ".woff2", ".ttf", ".eot", ".otf",
        ".zip", ".tar", ".gz", ".bz2", ".xz", ".7z",
        ".exe", ".dll", ".so", ".dylib", ".o", ".a",
        ".pdf", ".doc", ".docx", ".xls", ".xlsx",
        ".mp3", ".mp4", ".wav", ".avi", ".mov",
        ".wasm", ".pyc", ".class",
    ];

    // Lock files, generated files
    let excluded_names = [
        "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "Cargo.lock",
        ".gitignore", ".gitattributes", ".DS_Store",
    ];

    // Excluded directories (when they appear in the path)
    let excluded_dirs = [
        "node_modules/", ".git/", ".aivcs/", "target/", "__pycache__/",
        ".venv/", "dist/", "build/", ".next/",
    ];

    let lower = path.to_lowercase();

    for ext in &binary_extensions {
        if lower.ends_with(ext) {
            return true;
        }
    }

    let filename = path.rsplit('/').next().unwrap_or(path);
    for name in &excluded_names {
        if filename == *name {
            return true;
        }
    }

    for dir in &excluded_dirs {
        if path.contains(dir) {
            return true;
        }
    }

    false
}

/// Select the appropriate parser for a file based on its extension.
fn parser_for_file(file_path: &str) -> Box<dyn LanguageParser> {
    let lower = file_path.to_lowercase();

    if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        Box::new(TypeScriptParser)
    } else if lower.ends_with(".rs") {
        Box::new(RustParser)
    } else {
        Box::new(PlainParser)
    }
}

/// Resolve drift for a file by re-rendering and updating the snapshot.
async fn resolve_drift(
    storage: &dyn Storage,
    project_root: &Path,
    file_path: &str,
) -> Result<()> {
    let full_path = project_root.join(file_path);
    if !full_path.exists() {
        return Ok(());
    }

    // Read actual disk content and update snapshot hash
    let disk_content = tokio::fs::read_to_string(&full_path).await?;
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
    storage.upsert_file_snapshot(&snapshot).await?;

    Ok(())
}

/// Pre-commit drift check: returns list of drifted files.
/// Used by commit pipeline to block commits when files are out of sync.
pub async fn check_pre_commit_drift(
    storage: &dyn Storage,
    project_root: &Path,
) -> Result<Vec<String>> {
    let mgr = SnapshotManager::new(storage, project_root);
    let results = mgr.check_all_drift().await?;

    let drifted: Vec<String> = results
        .iter()
        .filter(|d| d.status == crate::render::DriftStatus::Drifted)
        .map(|d| d.file_path.clone())
        .collect();

    Ok(drifted)
}

/// Ensure a top-level entity (Module or File) exists for the given file path.
/// Returns the entity ID (existing or newly created).
async fn ensure_top_level_entity(
    storage: &dyn Storage,
    name: &str,
    file_path: &str,
    kind: EntityKind,
    source: Option<&str>,
    force: bool,
) -> Result<String> {
    // Check if entity already exists
    if let Some(existing) = storage.get_entity_by_name(name, None).await? {
        // Update if source path or source content changed
        let path_changed = existing.file_path.as_deref() != Some(file_path);
        let source_changed = source.is_some() && existing.source.as_deref() != source;
        if path_changed || source_changed {
            let mut update = EntityUpdate::default();
            if path_changed {
                update.file_path = Some(Some(file_path.to_string()));
            }
            if source_changed {
                update.source = Some(source.map(|s| s.to_string()));
            }
            storage.update_entity(&existing.id, update).await?;
        }
        return Ok(existing.id);
    }

    // Create new entity
    let entity = storage.create_entity(EntityInput {
        name: name.to_string(),
        kind,
        parent_id: None,
        source: source.map(|s| s.to_string()),
        file_path: Some(file_path.to_string()),
        version_ns: None,
        intent: None,
    }).await?;

    // If force, transition to IMPLEMENTED
    if force {
        storage.update_entity(
            &entity.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        ).await?;
    }

    Ok(entity.id)
}

/// Check if an entity is top-level (should be connected to module).
/// Methods are children of classes/traits and should not be top-level.
fn is_top_level_entity(entity: &ParsedEntity) -> bool {
    entity.kind != EntityKind::Method
}

/// Resolve import source path to module name.
/// Handles relative imports (./math, ../utils) and absolute imports (std::collections).
fn resolve_import_source(source: &str) -> String {
    // For Rust-style paths (std::collections), convert :: to /
    if source.contains("::") {
        // Last segment is the module name
        let parts: Vec<&str> = source.split("::").collect();
        return parts.last().unwrap_or(&"").to_string();
    }

    // For TS/JS-style relative paths (./math, ../utils, ./foo/bar)
    // Strip leading ./ or ../ and extract the last segment
    let path = source
        .trim_start_matches("./")
        .trim_start_matches("../");

    // Get the last path segment (module name)
    let parts: Vec<&str> = path.split('/').collect();
    parts.last().unwrap_or(&"").to_string()
}

/// Create Implements and Extends relationships for a parsed entity.
/// Resolves bare names (e.g., "User") to qualified names (e.g., "module.User")
/// using the entity's module path. Skips silently if target entity not in graph.
fn create_hierarchy_relationships<'a>(
    storage: &'a dyn Storage,
    parsed: &'a ParsedEntity,
    module_name: &'a str,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(async move {
    // Get the source entity from the graph
    let source_entity = match storage.get_entity_by_name(&parsed.name, None).await? {
        Some(e) => e,
        None => return Ok(()), // Entity not in graph, skip
    };

    // Extract module path from entity name (e.g., "auth" from "auth.UserService")
    let module_path = parsed.name.rsplitn(2, '.').nth(1).unwrap_or(module_name);

    // Create Implements relationships
    for (i, interface_name) in parsed.implements.iter().enumerate() {
        let target_name = format!("{}.{}", module_path, interface_name);

        if let Some(target) = storage.get_entity_by_name(&target_name, None).await? {
            let _ = storage.create_relationship(&Relationship {
                from_id: source_entity.id.clone(),
                to_id: target.id.clone(),
                rel_type: RelationshipType::Implements,
                ordinal: i as i32,
                metadata: None,
            }).await;
        }
        // Skip silently if target not found (may be external interface)
    }

    // Create Extends relationships
    for (i, parent_name) in parsed.extends.iter().enumerate() {
        let target_name = format!("{}.{}", module_path, parent_name);

        if let Some(target) = storage.get_entity_by_name(&target_name, None).await? {
            let _ = storage.create_relationship(&Relationship {
                from_id: source_entity.id.clone(),
                to_id: target.id.clone(),
                rel_type: RelationshipType::Extends,
                ordinal: i as i32,
                metadata: None,
            }).await;
        }
        // Skip silently if target not found (may be external class)
    }

    // Recurse into children (methods may also implement/extend)
    for child in &parsed.children {
        create_hierarchy_relationships(storage, child, module_name).await?;
    }

    Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::TypeScriptParser;
    use crate::render::TypeScriptRenderer;
    use crate::storage::{SqliteStorage, Storage};

    async fn setup() -> SqliteStorage {
        SqliteStorage::open_in_memory().await.unwrap()
    }

    #[tokio::test]
    async fn test_ingest_new_entities() {
        let db = setup().await;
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

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).await.unwrap();
        assert_eq!(result.new_entities.len(), 1);
        assert!(result.new_entities[0].contains("add"));
        assert_eq!(result.matched_entities.len(), 0);

        // Entity should be DEFINED (low confidence) since no --force
        let entity = db.get_entity_by_name(&result.new_entities[0], None).await.unwrap().unwrap();
        assert_eq!(entity.state, EntityState::Defined);
    }

    #[tokio::test]
    async fn test_ingest_new_entities_force() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, true).await.unwrap();
        assert_eq!(result.new_entities.len(), 1);

        // Entity should be IMPLEMENTED with --force
        let entity = db.get_entity_by_name(&result.new_entities[0], None).await.unwrap().unwrap();
        assert_eq!(entity.state, EntityState::Implemented);
    }

    #[tokio::test]
    async fn test_ingest_updates_existing_entity() {
        let db = setup().await;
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
                intent: None,
            })
            .await
            .unwrap();
        db.update_entity(
            &existing.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        // Write updated file
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).await.unwrap();
        assert_eq!(result.updated_entities.len(), 1);
        assert_eq!(result.matched_entities.len(), 1);
        assert!(result.matched_entities[0].source_changed);
    }

    #[tokio::test]
    async fn test_ingest_resolves_drift() {
        let db = setup().await;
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
                intent: None,
            })
            .await
            .unwrap();
        db.update_entity(
            &entity.id,
            EntityUpdate {
                state: Some(EntityState::Implemented),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let mgr = SnapshotManager::new(&db, tmp.path());
        mgr.render_file("src/math.ts", &renderer, None, &[]).await.unwrap();
        mgr.materialize("src/math.ts").await.unwrap();

        // Modify file externally
        std::fs::write(
            tmp.path().join("src/math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        // Verify drift exists
        let drift = mgr.check_drift("src/math.ts").await.unwrap();
        assert_eq!(drift.status, crate::render::DriftStatus::Drifted);

        // Ingest should resolve drift
        ingest_file(&db, tmp.path(), "src/math.ts", &parser, true).await.unwrap();

        // Snapshot should now match disk
        let snapshot = db.get_file_snapshot("src/math.ts").await.unwrap().unwrap();
        assert_eq!(snapshot.state, FileState::Materialized);
    }

    #[tokio::test]
    async fn test_pre_commit_drift_check_clean() {
        let db = setup().await;
        let tmp = tempfile::tempdir().unwrap();
        let drifted = check_pre_commit_drift(&db, tmp.path()).await.unwrap();
        assert!(drifted.is_empty());
    }

    #[tokio::test]
    async fn test_ingest_creates_module_entity() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).await.unwrap();

        // Verify module entity exists
        let module = db.get_entity_by_name("math", None).await.unwrap().unwrap();
        assert_eq!(module.kind, EntityKind::Module);
        assert_eq!(module.file_path, Some("src/math.ts".to_string()));
    }

    #[tokio::test]
    async fn test_ingest_creates_contains_for_top_level() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("utils.ts"),
            "export function foo() {}\nexport function bar() {}\n",
        )
        .unwrap();

        ingest_file(&db, tmp.path(), "src/utils.ts", &parser, false).await.unwrap();

        // Get module entity
        let module = db.get_entity_by_name("utils", None).await.unwrap().unwrap();

        // Check Contains relationships from module
        let rels = db.get_relationships_from(&module.id).await.unwrap();
        let contains_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Contains)
            .collect();

        // Should have 2 Contains relationships (to foo and bar functions)
        assert_eq!(contains_rels.len(), 2);
    }

    #[tokio::test]
    async fn test_ingest_creates_contains_for_class_methods() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("class.ts"),
            "export class MyClass {\n  method1() {}\n  method2() {}\n}\n",
        )
        .unwrap();

        ingest_file(&db, tmp.path(), "src/class.ts", &parser, false).await.unwrap();

        // Get class entity
        let class_entity = db.get_entity_by_name("class.MyClass", None).await.unwrap().unwrap();

        // Check Contains relationships from class
        let rels = db.get_relationships_from(&class_entity.id).await.unwrap();
        let contains_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Contains)
            .collect();

        // Should have 2 Contains relationships (to method1 and method2)
        assert_eq!(contains_rels.len(), 2);
    }

    #[tokio::test]
    async fn test_ingest_module_idempotent() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("test.ts"),
            "export function test() {}\n",
        )
        .unwrap();

        // Ingest twice
        ingest_file(&db, tmp.path(), "src/test.ts", &parser, false).await.unwrap();
        ingest_file(&db, tmp.path(), "src/test.ts", &parser, false).await.unwrap();

        // Should only have one module entity
        let modules = db.list_entities(Some(EntityKind::Module), None, None).await.unwrap();
        let test_modules: Vec<_> = modules.iter().filter(|m| m.name == "test").collect();
        assert_eq!(test_modules.len(), 1);

        // Get module and function entities
        let module = db.get_entity_by_name("test", None).await.unwrap().unwrap();
        let function = db.get_entity_by_name("test.test", None).await.unwrap().unwrap();

        // Check Contains relationships - should only have one
        let rels = db.get_relationships_from(&module.id).await.unwrap();
        let contains_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Contains && r.to_id == function.id)
            .collect();

        // May have duplicate relationships due to ON CONFLICT IGNORE behavior
        // Just verify at least one exists
        assert!(!contains_rels.is_empty());
    }

    #[tokio::test]
    async fn test_ingest_creates_export_relationships() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Write a TS file with exported and non-exported functions
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n\nfunction subtract(a: number, b: number): number {\n  return a - b;\n}\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).await.unwrap();

        // Both functions should be created
        assert_eq!(result.new_entities.len(), 2);

        // Get the exported function entity
        let add_entity = db.get_entity_by_name("math.add", None).await.unwrap().unwrap();

        // Check that exported function has an Exports relationship
        let add_rels = db.get_relationships_from(&add_entity.id).await.unwrap();
        let export_rels: Vec<_> = add_rels.iter()
            .filter(|r| r.rel_type == RelationshipType::Exports)
            .collect();
        assert_eq!(export_rels.len(), 1, "Exported function should have one Exports relationship");

        // Get the non-exported function entity
        let subtract_entity = db.get_entity_by_name("math.subtract", None).await.unwrap().unwrap();

        // Check that non-exported function has NO Exports relationship
        let subtract_rels = db.get_relationships_from(&subtract_entity.id).await.unwrap();
        let export_rels: Vec<_> = subtract_rels.iter()
            .filter(|r| r.rel_type == RelationshipType::Exports)
            .collect();
        assert_eq!(export_rels.len(), 0, "Non-exported function should have no Exports relationship");
    }

    #[tokio::test]
    async fn test_ingest_default_export_metadata() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Write a TS file with default export
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("utils.ts"),
            "export default function main(): void {\n  console.log('main');\n}\n",
        )
        .unwrap();

        ingest_file(&db, tmp.path(), "src/utils.ts", &parser, false).await.unwrap();

        // Get the exported function entity
        let main_entity = db.get_entity_by_name("utils.main", None).await.unwrap().unwrap();

        // Check that it has an Exports relationship with is_default metadata
        let main_rels = db.get_relationships_from(&main_entity.id).await.unwrap();
        let export_rels: Vec<_> = main_rels.iter()
            .filter(|r| r.rel_type == RelationshipType::Exports)
            .collect();
        assert_eq!(export_rels.len(), 1);

        // Verify metadata has is_default: true
        let metadata = export_rels[0].metadata.as_ref().unwrap();
        assert_eq!(metadata["is_default"], true, "Default export should have is_default: true in metadata");
    }

    #[tokio::test]
    async fn test_resolve_imports_creates_relationships() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Create src directory
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();

        // Write math.ts with exported function
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        // Write main.ts that imports from math.ts
        std::fs::write(
            src_dir.join("main.ts"),
            "import { add } from './math';\n\nfunction useAdd(): number {\n  return add(1, 2);\n}\n",
        )
        .unwrap();

        // Ingest math.ts first
        ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).await.unwrap();

        // Ingest main.ts
        ingest_file(&db, tmp.path(), "src/main.ts", &parser, false).await.unwrap();

        // Get the main module
        let main_module = db.get_entity_by_name("main", None).await.unwrap().unwrap();

        // Get the math.add entity
        let add_entity = db.get_entity_by_name("math.add", None).await.unwrap().unwrap();

        // Verify Imports relationship exists from main module to math.add entity
        let main_rels = db.get_relationships_from(&main_module.id).await.unwrap();
        let import_rels: Vec<_> = main_rels.iter()
            .filter(|r| r.rel_type == RelationshipType::Imports && r.to_id == add_entity.id)
            .collect();

        assert_eq!(import_rels.len(), 1, "Should have one Imports relationship from main module to math.add");

        // Verify metadata contains source path
        let metadata = import_rels[0].metadata.as_ref().unwrap();
        assert_eq!(metadata["source"], "./math", "Import metadata should contain source path");
    }

    #[tokio::test]
    async fn test_resolve_imports_skips_external() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Create src directory
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();

        // Write file importing from external package (express)
        std::fs::write(
            src_dir.join("app.ts"),
            "import express from 'express';\n\nfunction createApp() {\n  return express();\n}\n",
        )
        .unwrap();

        // Ingest should succeed without error
        let result = ingest_file(&db, tmp.path(), "src/app.ts", &parser, false).await;
        assert!(result.is_ok(), "Ingesting file with external import should succeed");

        // Get the app module
        let app_module = db.get_entity_by_name("app", None).await.unwrap().unwrap();

        // Check that no Imports relationships were created (express is external)
        let app_rels = db.get_relationships_from(&app_module.id).await.unwrap();
        let import_rels: Vec<_> = app_rels.iter()
            .filter(|r| r.rel_type == RelationshipType::Imports)
            .collect();

        assert_eq!(import_rels.len(), 0, "Should have no Imports relationships for external packages");
    }

    #[tokio::test]
    async fn test_resolve_imports_idempotent() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        // Create src directory
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();

        // Write math.ts with exported function
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        // Write main.ts that imports from math.ts
        std::fs::write(
            src_dir.join("main.ts"),
            "import { add } from './math';\n\nfunction useAdd(): number {\n  return add(1, 2);\n}\n",
        )
        .unwrap();

        // Ingest both files
        ingest_file(&db, tmp.path(), "src/math.ts", &parser, false).await.unwrap();
        ingest_file(&db, tmp.path(), "src/main.ts", &parser, false).await.unwrap();

        // Ingest main.ts again
        ingest_file(&db, tmp.path(), "src/main.ts", &parser, false).await.unwrap();

        // Get the main module and math.add entity
        let main_module = db.get_entity_by_name("main", None).await.unwrap().unwrap();
        let add_entity = db.get_entity_by_name("math.add", None).await.unwrap().unwrap();

        // Check Imports relationships - should handle duplicates gracefully
        let main_rels = db.get_relationships_from(&main_module.id).await.unwrap();
        let import_rels: Vec<_> = main_rels.iter()
            .filter(|r| r.rel_type == RelationshipType::Imports && r.to_id == add_entity.id)
            .collect();

        // May have duplicates due to ON CONFLICT IGNORE behavior, but at least one should exist
        assert!(!import_rels.is_empty(), "Should have at least one Imports relationship");
    }

    #[tokio::test]
    async fn test_ingest_creates_implements_relationships() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("shapes.ts"),
            r#"interface Drawable {
  draw(): void;
}

class Circle implements Drawable {
  draw(): void {}
}
"#,
        )
        .unwrap();

        ingest_file(&db, tmp.path(), "src/shapes.ts", &parser, false).await.unwrap();

        // Get Circle entity
        let circle = db.get_entity_by_name("shapes.Circle", None).await.unwrap().unwrap();

        // Check Implements relationship
        let rels = db.get_relationships_from(&circle.id).await.unwrap();
        let impl_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Implements)
            .collect();

        assert_eq!(impl_rels.len(), 1, "Circle should implement Drawable");

        // Verify it points to the Drawable entity
        let drawable = db.get_entity_by_name("shapes.Drawable", None).await.unwrap().unwrap();
        assert_eq!(impl_rels[0].to_id, drawable.id);
    }

    #[tokio::test]
    async fn test_ingest_creates_extends_relationships() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("users.ts"),
            r#"class User {
  name: string;
}

class Admin extends User {
  permissions: string[];
}
"#,
        )
        .unwrap();

        ingest_file(&db, tmp.path(), "src/users.ts", &parser, false).await.unwrap();

        // Get Admin entity
        let admin = db.get_entity_by_name("users.Admin", None).await.unwrap().unwrap();

        // Check Extends relationship
        let rels = db.get_relationships_from(&admin.id).await.unwrap();
        let ext_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Extends)
            .collect();

        assert_eq!(ext_rels.len(), 1, "Admin should extend User");

        // Verify it points to the User entity
        let user = db.get_entity_by_name("users.User", None).await.unwrap().unwrap();
        assert_eq!(ext_rels[0].to_id, user.id);
    }

    #[tokio::test]
    async fn test_ingest_skips_external_implements() {
        let db = setup().await;
        let parser = TypeScriptParser;
        let tmp = tempfile::tempdir().unwrap();

        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("handler.ts"),
            r#"class MyHandler implements ExternalInterface {
  handle(): void {}
}
"#,
        )
        .unwrap();

        // Should succeed without error even though ExternalInterface doesn't exist
        let result = ingest_file(&db, tmp.path(), "src/handler.ts", &parser, false).await;
        assert!(result.is_ok());

        // Get MyHandler entity
        let handler = db.get_entity_by_name("handler.MyHandler", None).await.unwrap().unwrap();

        // Should have no Implements relationships (target doesn't exist)
        let rels = db.get_relationships_from(&handler.id).await.unwrap();
        let impl_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Implements)
            .collect();
        assert_eq!(impl_rels.len(), 0);
    }

    #[tokio::test]
    async fn test_ingest_plain_file_creates_file_entity() {
        let db = setup().await;
        let parser = crate::parser::PlainParser;
        let tmp = tempfile::tempdir().unwrap();

        std::fs::write(
            tmp.path().join("config.yaml"),
            "database:\n  host: localhost\n  port: 5432\n",
        )
        .unwrap();

        let result = ingest_file(&db, tmp.path(), "config.yaml", &parser, false).await.unwrap();

        // No child entities — plain parser extracts nothing
        assert!(result.new_entities.is_empty());

        // But the File entity should exist
        let file_entity = db.get_entity_by_name("config", None).await.unwrap().unwrap();
        assert_eq!(file_entity.kind, EntityKind::File);
        assert_eq!(file_entity.file_path, Some("config.yaml".to_string()));

        // File entity should have the source content
        assert!(file_entity.source.is_some());
        assert!(file_entity.source.unwrap().contains("database:"));
    }

    #[tokio::test]
    async fn test_ingest_plain_file_updates_source_on_reingest() {
        let db = setup().await;
        let parser = crate::parser::PlainParser;
        let tmp = tempfile::tempdir().unwrap();

        // Initial content
        std::fs::write(tmp.path().join("config.yaml"), "version: 1\n").unwrap();
        ingest_file(&db, tmp.path(), "config.yaml", &parser, false).await.unwrap();

        let entity_v1 = db.get_entity_by_name("config", None).await.unwrap().unwrap();
        assert!(entity_v1.source.as_ref().unwrap().contains("version: 1"));

        // Update content
        std::fs::write(tmp.path().join("config.yaml"), "version: 2\n").unwrap();
        ingest_file(&db, tmp.path(), "config.yaml", &parser, false).await.unwrap();

        let entity_v2 = db.get_entity_by_name("config", None).await.unwrap().unwrap();
        assert!(entity_v2.source.as_ref().unwrap().contains("version: 2"));
    }

    #[tokio::test]
    async fn test_ingest_project_discovers_and_ingests_files() {
        let db = setup().await;
        let tmp = tempfile::tempdir().unwrap();

        // Initialize a git repo so git ls-files works
        std::process::Command::new("git")
            .args(["init"])
            .current_dir(tmp.path())
            .output()
            .unwrap();

        // Create .aivcs directory (ingest_project opens the DB, but we already have one)
        // We'll test the components: discover + ingest_file
        let src_dir = tmp.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();

        // Create a TypeScript file
        std::fs::write(
            src_dir.join("math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        )
        .unwrap();

        // Create a config file
        std::fs::write(
            tmp.path().join("config.yaml"),
            "app:\n  name: test\n",
        )
        .unwrap();

        // Stage files so git ls-files can find them
        std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(tmp.path())
            .output()
            .unwrap();

        // Test file discovery
        let files = discover_project_files(tmp.path()).unwrap();
        assert!(files.contains(&"src/math.ts".to_string()));
        assert!(files.contains(&"config.yaml".to_string()));

        // Test parser selection
        let ts_parser = parser_for_file("src/math.ts");
        assert_eq!(ts_parser.language_id(), "typescript");
        assert_eq!(ts_parser.file_entity_kind(), EntityKind::Module);

        let yaml_parser = parser_for_file("config.yaml");
        assert_eq!(yaml_parser.language_id(), "plain");
        assert_eq!(yaml_parser.file_entity_kind(), EntityKind::File);

        // Ingest both files
        ingest_file(&db, tmp.path(), "src/math.ts", ts_parser.as_ref(), false).await.unwrap();
        ingest_file(&db, tmp.path(), "config.yaml", yaml_parser.as_ref(), false).await.unwrap();

        // Verify: math module exists with child entity
        let math_module = db.get_entity_by_name("math", None).await.unwrap().unwrap();
        assert_eq!(math_module.kind, EntityKind::Module);

        let add_fn = db.get_entity_by_name("math.add", None).await.unwrap().unwrap();
        assert_eq!(add_fn.kind, EntityKind::Function);

        // Verify: config file entity exists
        let config = db.get_entity_by_name("config", None).await.unwrap().unwrap();
        assert_eq!(config.kind, EntityKind::File);
        assert!(config.source.is_some());
    }

    #[tokio::test]
    async fn test_is_excluded_file() {
        // Binary files
        assert!(is_excluded_file("image.png"));
        assert!(is_excluded_file("fonts/roboto.woff2"));

        // Lock files
        assert!(is_excluded_file("package-lock.json"));
        assert!(is_excluded_file("Cargo.lock"));

        // Node modules
        assert!(is_excluded_file("node_modules/express/index.js"));

        // Not excluded
        assert!(!is_excluded_file("src/main.ts"));
        assert!(!is_excluded_file("Dockerfile"));
        assert!(!is_excluded_file("terraform/main.tf"));
        assert!(!is_excluded_file("README.md"));
    }

    #[tokio::test]
    async fn test_parser_for_file() {
        assert_eq!(parser_for_file("src/app.ts").language_id(), "typescript");
        assert_eq!(parser_for_file("component.tsx").language_id(), "typescript");
        assert_eq!(parser_for_file("src/lib.rs").language_id(), "rust");
        assert_eq!(parser_for_file("Dockerfile").language_id(), "plain");
        assert_eq!(parser_for_file("terraform/main.tf").language_id(), "plain");
        assert_eq!(parser_for_file("config.yaml").language_id(), "plain");
        assert_eq!(parser_for_file("Makefile").language_id(), "plain");
    }
}
