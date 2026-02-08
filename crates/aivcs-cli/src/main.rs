use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use aivcs_core::model::*;
use aivcs_core::storage::{SqliteStorage, Storage};

/// AI-VCS: Entity-first version control for AI-assisted development
#[derive(Parser)]
#[command(name = "aivcs", version, about)]
struct Cli {
    /// Output as JSON (matches MCP tool schemas)
    #[arg(long, global = true)]
    json: bool,

    /// Path to project root (default: current directory)
    #[arg(long, global = true)]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new AI-VCS project
    Init {
        /// Project name
        #[arg(long)]
        name: Option<String>,
        /// Storage backend: sqlite (default) or postgresql
        #[arg(long, default_value = "sqlite")]
        backend: String,
        /// PostgreSQL connection string (required when --backend=postgresql)
        #[arg(long)]
        pg_url: Option<String>,
    },

    /// Get a single entity by name or ID
    Get {
        /// Entity name or ID
        name: String,
        /// Include source code in output
        #[arg(long)]
        source: bool,
        /// Include relationships in output
        #[arg(long)]
        relationships: bool,
    },

    /// List entities with optional filters
    List {
        /// Filter by entity kind (function, class, type, etc.)
        #[arg(long)]
        kind: Option<String>,
        /// Filter by entity state (DEFINED, SPECIFIED, IMPLEMENTED, etc.)
        #[arg(long)]
        state: Option<String>,
    },

    /// Show project status: entity counts, active chains, drift
    Status,

    /// Render a file from the entity graph
    Render {
        /// File path to render
        file: String,
        /// Also write to disk
        #[arg(long)]
        materialize: bool,
    },

    /// Check for drift between snapshots and disk files
    Drift,

    /// Ingest files from disk into the entity graph
    Ingest {
        /// File path to ingest (required unless --recursive)
        file: Option<String>,
        /// Language (typescript or rust) — auto-detected with --recursive
        #[arg(long)]
        lang: Option<String>,
        /// Override: mark ingested entities as IMPLEMENTED (default: DEFINED)
        #[arg(long)]
        force: bool,
        /// Recursively ingest all files in the project
        #[arg(long)]
        recursive: bool,
    },

    /// Show entity change history
    History {
        /// Entity name or ID
        name: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let root = cli.root.unwrap_or_else(|| {
        std::env::current_dir().expect("cannot determine current directory")
    });

    match cli.command {
        Commands::Init { name, backend, pg_url } => cmd_init(&root, name.as_deref(), &backend, pg_url.as_deref(), cli.json).await,
        Commands::Get {
            name,
            source,
            relationships,
        } => cmd_get(&root, &name, source, relationships, cli.json).await,
        Commands::List { kind, state } => cmd_list(&root, kind.as_deref(), state.as_deref(), cli.json).await,
        Commands::Status => cmd_status(&root, cli.json).await,
        Commands::Render { file, materialize } => cmd_render(&root, &file, materialize, cli.json).await,
        Commands::Drift => cmd_drift(&root, cli.json).await,
        Commands::Ingest { file, lang, force, recursive } => {
            if recursive {
                cmd_ingest_recursive(&root, force, cli.json).await
            } else {
                let file = file.unwrap_or_else(|| {
                    eprintln!("Error: <FILE> is required unless --recursive is specified");
                    std::process::exit(1);
                });
                let lang = lang.unwrap_or_else(|| "typescript".to_string());
                cmd_ingest(&root, &file, &lang, force, cli.json).await
            }
        }
        Commands::History { name } => cmd_history(&root, &name, cli.json).await,
    }
}

async fn open_db(root: &Path) -> Result<Box<dyn Storage>> {
    // Try to load config
    let config = aivcs_core::config::AivcsConfig::load(root);

    match config {
        Ok(cfg) if cfg.is_postgresql() => {
            // Check for AIVCS_PG_URL env var override
            let connection = std::env::var("AIVCS_PG_URL")
                .ok()
                .or(cfg.storage.connection)
                .context("PostgreSQL backend requires a connection string (set in config or AIVCS_PG_URL)")?;

            #[cfg(feature = "postgresql")]
            {
                let storage = aivcs_core::storage::PostgresStorage::connect_with_schema(
                    &connection,
                    &cfg.storage.schema,
                )
                .await
                .context("failed to connect to PostgreSQL")?;
                Ok(Box::new(storage))
            }
            #[cfg(not(feature = "postgresql"))]
            {
                let _ = connection;
                anyhow::bail!("PostgreSQL backend requires the 'postgresql' feature. Rebuild with: cargo build --features postgresql");
            }
        }
        _ => {
            // Default: SQLite
            let db_path = root.join(".aivcs/aivcs.db");
            if !db_path.exists() {
                anyhow::bail!(
                    "not an AI-VCS project (no .aivcs/aivcs.db). Run `aivcs init` first."
                );
            }
            let storage = SqliteStorage::open(&db_path).await.context("failed to open database")?;
            Ok(Box::new(storage))
        }
    }
}

// ================================================================
// Commands
// ================================================================

async fn cmd_init(root: &Path, name: Option<&str>, backend: &str, pg_url: Option<&str>, json: bool) -> Result<()> {
    let aivcs_dir = root.join(".aivcs");
    std::fs::create_dir_all(&aivcs_dir)?;

    let config_path = aivcs_dir.join("config.toml");
    if config_path.exists() {
        if json {
            println!(
                "{}",
                serde_json::json!({"status": "already_initialized", "path": root.display().to_string()})
            );
        } else {
            println!("Already initialized at {}", root.display());
        }
        return Ok(());
    }

    // Validate backend
    if backend != "sqlite" && backend != "postgresql" {
        anyhow::bail!("Invalid backend '{}'. Use 'sqlite' or 'postgresql'.", backend);
    }

    if backend == "postgresql" && pg_url.is_none() {
        anyhow::bail!("--pg-url is required when --backend=postgresql");
    }

    // Create database based on backend
    let db: Box<dyn Storage> = if backend == "postgresql" {
        #[cfg(feature = "postgresql")]
        {
            let storage = aivcs_core::storage::PostgresStorage::connect(pg_url.unwrap())
                .await
                .context("failed to connect to PostgreSQL")?;
            Box::new(storage)
        }
        #[cfg(not(feature = "postgresql"))]
        {
            anyhow::bail!("PostgreSQL backend requires the 'postgresql' feature. Rebuild with: cargo build --features postgresql");
        }
    } else {
        let db_path = aivcs_dir.join("aivcs.db");
        let storage = SqliteStorage::open(&db_path).await?;
        Box::new(storage)
    };

    // Seed primitive types for TypeScript
    let ts_primitives = [
        "string", "number", "boolean", "null", "undefined", "void", "never",
        "any", "unknown", "symbol", "bigint",
    ];
    for prim in &ts_primitives {
        let _ = db.create_type_node(TypeNodeInput {
            id: prim.to_string(),
            kind: TypeKind::Primitive,
            language: Some("typescript".into()),
            defined_by: None,
            package: None,
            version: None,
        }).await;
    }

    // Seed primitive types for Rust
    let rust_primitives = [
        "bool", "char", "str", "String",
        "i8", "i16", "i32", "i64", "i128", "isize",
        "u8", "u16", "u32", "u64", "u128", "usize",
        "f32", "f64", "()",
    ];
    for prim in &rust_primitives {
        let _ = db.create_type_node(TypeNodeInput {
            id: prim.to_string(),
            kind: TypeKind::Primitive,
            language: Some("rust".into()),
            defined_by: None,
            package: None,
            version: None,
        }).await;
    }

    // Write config
    let project_name = name.unwrap_or_else(|| {
        root.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
    });

    let storage_section = if backend == "postgresql" {
        format!(
            r#"[storage]
backend = "postgresql"
connection = "{}"
schema = "aivcs"
db_path = ".aivcs/aivcs.db"
"#,
            pg_url.unwrap()
        )
    } else {
        r#"[storage]
backend = "sqlite"
db_path = ".aivcs/aivcs.db"
"#
        .to_string()
    };

    let config = format!(
        r#"[project]
name = "{project_name}"
version = "0.1.0"

[languages.typescript]
source_root = "src"
file_extensions = [".ts", ".tsx"]
test_command = "npx vitest run --reporter=json {{file}}"

[languages.rust]
source_root = "src"
file_extensions = [".rs"]
test_command = "cargo test --lib {{module}} -- --exact"

[embedding]
backend = "onnx"
model = "all-MiniLM-L6-v2"
dimension = 384

{storage_section}"#
    );
    std::fs::write(&config_path, config)?;

    let db_display = if backend == "postgresql" {
        format!("PostgreSQL ({})", pg_url.unwrap())
    } else {
        ".aivcs/aivcs.db".to_string()
    };

    if json {
        println!(
            "{}",
            serde_json::json!({
                "status": "initialized",
                "path": root.display().to_string(),
                "project_name": project_name,
                "backend": backend,
            })
        );
    } else {
        println!("Initialized AI-VCS project '{}' at {}", project_name, root.display());
        println!("  Backend:  {}", backend);
        println!("  Database: {}", db_display);
        println!("  Config:   .aivcs/config.toml");
    }

    Ok(())
}

async fn cmd_get(root: &Path, name: &str, include_source: bool, include_rels: bool, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    // Try by name first, then by ID
    let entity = match db.get_entity_by_name(name, None).await? {
        Some(e) => Some(e),
        None => db.get_entity(name).await.ok().flatten(),
    };

    let Some(entity) = entity else {
        if json {
            println!("{}", serde_json::json!({"error": "entity not found", "name": name}));
        } else {
            eprintln!("Entity not found: {}", name);
        }
        return Ok(());
    };

    if json {
        let mut obj = serde_json::json!({
            "id": entity.id,
            "name": entity.name,
            "kind": entity.kind.as_str(),
            "state": entity.state.as_str(),
            "file_path": entity.file_path,
        });

        if include_source {
            obj["source"] = serde_json::json!(entity.source);
        }

        if include_rels {
            let from = db.get_relationships_from(&entity.id).await?;
            let to = db.get_relationships_to(&entity.id).await?;
            obj["relationships_from"] = serde_json::to_value(&from)?;
            obj["relationships_to"] = serde_json::to_value(&to)?;
        }

        println!("{}", serde_json::to_string_pretty(&obj)?);
    } else {
        println!("{} ({}) [{}]", entity.name, entity.kind.as_str(), entity.state.as_str());
        if let Some(ref fp) = entity.file_path {
            println!("  file: {}", fp);
        }
        if include_source {
            if let Some(ref source) = entity.source {
                println!("  source:");
                for line in source.lines() {
                    println!("    {}", line);
                }
            }
        }
        if include_rels {
            let from = db.get_relationships_from(&entity.id).await?;
            let to = db.get_relationships_to(&entity.id).await?;
            if !from.is_empty() {
                println!("  outgoing:");
                for r in &from {
                    println!("    --{}--> {}", r.rel_type.as_str(), r.to_id);
                }
            }
            if !to.is_empty() {
                println!("  incoming:");
                for r in &to {
                    println!("    <--{}-- {}", r.rel_type.as_str(), r.from_id);
                }
            }
        }
    }

    Ok(())
}

async fn cmd_list(root: &Path, kind: Option<&str>, state: Option<&str>, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    let kind_filter = kind.and_then(EntityKind::from_str);
    let state_filter = state.and_then(EntityState::from_str);

    let entities = db.list_entities(kind_filter, state_filter, None).await?;

    if json {
        let items: Vec<serde_json::Value> = entities
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.id,
                    "name": e.name,
                    "kind": e.kind.as_str(),
                    "state": e.state.as_str(),
                    "file_path": e.file_path,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({"entities": items, "count": items.len()}))?);
    } else {
        if entities.is_empty() {
            println!("No entities found.");
        } else {
            for e in &entities {
                println!(
                    "  {} ({}) [{}]{}",
                    e.name,
                    e.kind.as_str(),
                    e.state.as_str(),
                    e.file_path
                        .as_ref()
                        .map(|p| format!(" — {}", p))
                        .unwrap_or_default()
                );
            }
            println!("\n{} entities total", entities.len());
        }
    }

    Ok(())
}

async fn cmd_status(root: &Path, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    let all_entities = db.list_entities(None, None, None).await?;
    let active_chains = db.list_chains(None, None).await?;
    let committed = active_chains
        .iter()
        .filter(|c| c.phase == ChainPhase::Committed)
        .count();
    let in_flight = active_chains
        .iter()
        .filter(|c| !c.phase.is_terminal())
        .count();
    let version = db.get_version().await?;

    // Count by kind
    let functions = all_entities.iter().filter(|e| e.kind == EntityKind::Function).count();
    let classes = all_entities.iter().filter(|e| e.kind == EntityKind::Class).count();
    let types = all_entities.iter().filter(|e| e.kind == EntityKind::Type).count();
    let tests = all_entities.iter().filter(|e| e.kind == EntityKind::Test).count();

    // Count by state
    let implemented = all_entities.iter().filter(|e| e.state == EntityState::Implemented).count();
    let defined = all_entities.iter().filter(|e| e.state == EntityState::Defined).count();
    let failing = all_entities.iter().filter(|e| e.state == EntityState::Failing).count();

    // File snapshots
    let drifted = db.list_file_snapshots(Some(FileState::Drifted)).await?.len();
    let materialized = db.list_file_snapshots(Some(FileState::Materialized)).await?.len();
    let snapshot_only = db.list_file_snapshots(Some(FileState::SnapshotOnly)).await?.len();

    // Embeddings
    let embeddings = db.count_embeddings().await?;

    if json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "version": version,
            "entities": {
                "total": all_entities.len(),
                "functions": functions,
                "classes": classes,
                "types": types,
                "tests": tests,
                "implemented": implemented,
                "defined": defined,
                "failing": failing,
            },
            "chains": {
                "total": active_chains.len(),
                "committed": committed,
                "in_flight": in_flight,
            },
            "files": {
                "materialized": materialized,
                "snapshot_only": snapshot_only,
                "drifted": drifted,
            },
            "embeddings": embeddings,
        }))?);
    } else {
        println!("AI-VCS Status (version {})", version);
        println!();
        println!("Entities: {} total", all_entities.len());
        println!("  {} functions, {} classes, {} types, {} tests", functions, classes, types, tests);
        println!("  {} implemented, {} defined, {} failing", implemented, defined, failing);
        println!();
        println!("Chains: {} total ({} committed, {} in-flight)", active_chains.len(), committed, in_flight);
        println!();
        println!("Files: {} materialized, {} snapshot-only, {} drifted", materialized, snapshot_only, drifted);
        println!();
        println!("Embeddings: {}", embeddings);
    }

    Ok(())
}

async fn cmd_render(root: &Path, file_path: &str, materialize: bool, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    let renderer = aivcs_core::render::TypeScriptRenderer;
    let mgr = aivcs_core::render::SnapshotManager::new(&db, root);

    // Get existing preamble if re-rendering
    let existing = db.get_file_snapshot(file_path).await?;
    let preamble = existing.as_ref().and_then(|s| s.preamble.as_deref());

    let snapshot = mgr.render_file(file_path, &renderer, preamble, &[]).await?;

    if materialize {
        mgr.materialize(file_path).await?;
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "file_path": snapshot.file_path,
            "hash": snapshot.hash,
            "state": if materialize { "materialized" } else { "snapshot_only" },
            "content": snapshot.content,
        }))?);
    } else {
        if materialize {
            println!("Rendered and materialized: {}", file_path);
        } else {
            println!("Rendered (snapshot only): {}", file_path);
        }
        println!("Hash: {}", snapshot.hash);
    }

    Ok(())
}

async fn cmd_drift(root: &Path, json: bool) -> Result<()> {
    let db = open_db(root).await?;
    let mgr = aivcs_core::render::SnapshotManager::new(&db, root);

    let results = mgr.check_all_drift().await?;

    if json {
        let items: Vec<serde_json::Value> = results
            .iter()
            .map(|d| {
                serde_json::json!({
                    "file_path": d.file_path,
                    "status": format!("{:?}", d.status),
                    "snapshot_hash": d.snapshot_hash,
                    "disk_hash": d.disk_hash,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "files": items,
            "drifted_count": results.iter().filter(|d| d.status == aivcs_core::render::DriftStatus::Drifted).count(),
        }))?);
    } else {
        let drifted: Vec<_> = results
            .iter()
            .filter(|d| d.status == aivcs_core::render::DriftStatus::Drifted)
            .collect();

        if drifted.is_empty() {
            println!("No drift detected. All materialized files match their snapshots.");
        } else {
            println!("{} file(s) have drifted:", drifted.len());
            for d in &drifted {
                println!("  {} (snapshot: {}..., disk: {}...)",
                    d.file_path,
                    &d.snapshot_hash[..8],
                    d.disk_hash.as_ref().map(|h| &h[..8]).unwrap_or("none"),
                );
            }
            println!("\nRun `aivcs ingest` to bring external changes into the graph.");
        }
    }

    Ok(())
}

async fn cmd_ingest(root: &Path, file_path: &str, lang: &str, force: bool, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    let parser: Box<dyn aivcs_core::parser::LanguageParser> = match lang {
        "typescript" | "ts" => Box::new(aivcs_core::parser::TypeScriptParser),
        "rust" | "rs" => Box::new(aivcs_core::parser::RustParser),
        other => anyhow::bail!("unsupported language: {}. Use 'typescript' or 'rust'.", other),
    };

    let result = aivcs_core::ingest::ingest_file(&db, root, file_path, parser.as_ref(), force).await?;

    if json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "status": "ingested",
            "file_path": result.file_path,
            "chain_id": result.chain_id,
            "new_entities": result.new_entities,
            "updated_entities": result.updated_entities,
            "matched_count": result.matched_entities.len(),
        }))?);
    } else {
        println!("Ingested: {}", result.file_path);
        if !result.new_entities.is_empty() {
            println!("  New entities ({}):", result.new_entities.len());
            for name in &result.new_entities {
                println!("    + {}{}", name, if force { "" } else { " [DEFINED]" });
            }
        }
        if !result.updated_entities.is_empty() {
            println!("  Updated entities ({}):", result.updated_entities.len());
            for name in &result.updated_entities {
                println!("    ~ {}", name);
            }
        }
        let unchanged = result.matched_entities.iter().filter(|m| !m.source_changed).count();
        if unchanged > 0 {
            println!("  Unchanged: {}", unchanged);
        }
        println!("  Chain: {}", result.chain_id);
    }

    Ok(())
}

async fn cmd_ingest_recursive(root: &Path, force: bool, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    let result = aivcs_core::ingest::ingest_project(&db, root, force).await?;

    if json {
        let file_summaries: Vec<serde_json::Value> = result.file_results.iter().map(|r| {
            serde_json::json!({
                "file_path": r.file_path,
                "chain_id": r.chain_id,
                "new_entities": r.new_entities.len(),
                "updated_entities": r.updated_entities.len(),
            })
        }).collect();

        let error_summaries: Vec<serde_json::Value> = result.errors.iter().map(|(path, err)| {
            serde_json::json!({ "file_path": path, "error": err })
        }).collect();

        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "status": "complete",
            "files_processed": result.files_processed,
            "files_skipped": result.files_skipped,
            "total_new_entities": result.total_new_entities,
            "total_updated_entities": result.total_updated_entities,
            "files": file_summaries,
            "errors": error_summaries,
        }))?);
    } else {
        println!("Recursive ingest complete");
        println!("  Files processed: {}", result.files_processed);
        if result.files_skipped > 0 {
            println!("  Files skipped:   {} (errors)", result.files_skipped);
        }
        println!("  New entities:    {}", result.total_new_entities);
        println!("  Updated:         {}", result.total_updated_entities);

        if !result.errors.is_empty() {
            println!("\nErrors:");
            for (path, err) in &result.errors {
                println!("  {} — {}", path, err);
            }
        }
    }

    Ok(())
}

async fn cmd_history(root: &Path, name: &str, json: bool) -> Result<()> {
    let db = open_db(root).await?;

    let entity = match db.get_entity_by_name(name, None).await? {
        Some(e) => Some(e),
        None => db.get_entity(name).await.ok().flatten(),
    };

    let Some(entity) = entity else {
        if json {
            println!("{}", serde_json::json!({"error": "entity not found", "name": name}));
        } else {
            eprintln!("Entity not found: {}", name);
        }
        return Ok(());
    };

    let diffs = aivcs_core::history::entity_history(&db, &entity.id).await?;

    if json {
        let items: Vec<serde_json::Value> = diffs
            .iter()
            .map(|d| {
                serde_json::json!({
                    "change_type": format!("{:?}", d.change_type),
                    "old_name": d.old_name,
                    "new_name": d.new_name,
                    "old_state": d.old_state.as_ref().map(|s| s.as_str()),
                    "new_state": d.new_state.as_ref().map(|s| s.as_str()),
                    "source_changed": d.old_source != d.new_source,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "entity_id": entity.id,
            "entity_name": entity.name,
            "changes": items,
            "change_count": items.len(),
        }))?);
    } else {
        println!("History for {} ({})", entity.name, entity.id);
        if diffs.is_empty() {
            println!("  No changes recorded.");
        } else {
            for (i, d) in diffs.iter().enumerate() {
                println!("  {}. {:?}", i + 1, d.change_type);
                if let (Some(old), Some(new)) = (&d.old_name, &d.new_name) {
                    if old != new {
                        println!("     renamed: {} → {}", old, new);
                    }
                }
                if let (Some(old), Some(new)) = (&d.old_state, &d.new_state) {
                    if old != new {
                        println!("     state: {} → {}", old.as_str(), new.as_str());
                    }
                }
                if d.old_source != d.new_source {
                    println!("     source changed");
                }
            }
        }
    }

    Ok(())
}
