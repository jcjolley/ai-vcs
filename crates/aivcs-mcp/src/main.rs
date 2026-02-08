use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use aivcs_core::embedding::{MockEmbedding, SemanticSearch};
use aivcs_core::graph::WhatIfAnalysis;
use aivcs_core::model::*;
use aivcs_core::parser::TypeScriptParser;
use aivcs_core::pipeline::*;
use aivcs_core::render::{SnapshotManager, TypeScriptRenderer};
use aivcs_core::storage::{SqliteStorage, Storage};

// ================================================================
// JSON-RPC types
// ================================================================

#[derive(Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: String,
    id: Option<Value>,
    method: String,
    params: Option<Value>,
}

#[derive(Serialize)]
struct JsonRpcResponse {
    jsonrpc: String,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
}

// ================================================================
// MCP types
// ================================================================

#[derive(Serialize)]
struct McpTool {
    name: String,
    description: String,
    #[serde(rename = "inputSchema")]
    input_schema: Value,
}

#[derive(Serialize)]
struct McpToolResult {
    content: Vec<McpContent>,
    #[serde(rename = "isError", skip_serializing_if = "Option::is_none")]
    is_error: Option<bool>,
}

#[derive(Serialize)]
struct McpContent {
    #[serde(rename = "type")]
    content_type: String,
    text: String,
}

#[derive(Serialize)]
struct McpPrompt {
    name: String,
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    arguments: Option<Vec<McpPromptArgument>>,
}

#[derive(Serialize)]
struct McpPromptArgument {
    name: String,
    description: String,
    required: bool,
}

// ================================================================
// Tool definitions
// ================================================================

fn tool_definitions() -> Vec<McpTool> {
    vec![
        McpTool {
            name: "aivcs_get".into(),
            description: "Get a single entity by name or ID. Returns intent (designer motivation) when available. Use include: [\"source\", \"relationships\"] to get full context. Start here when investigating an entity.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Entity name or ID"},
                    "include": {"type": "array", "items": {"type": "string"}, "description": "What to include: source, relationships, adr"}
                },
                "required": ["name"]
            }),
        },
        McpTool {
            name: "aivcs_list".into(),
            description: "List entities with optional filters. Use to survey the graph — find all functions, all DEFINED entities needing implementation, etc. Returns intent when available.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "description": "Filter by kind: function, class, type, test, module, interface, trait, enum"},
                    "state": {"type": "string", "description": "Filter by state: DEFINED, SPECIFIED, IMPLEMENTED, FAILING, DEPRECATED"},
                    "limit": {"type": "integer", "description": "Max results (default 50)"}
                }
            }),
        },
        McpTool {
            name: "aivcs_search".into(),
            description: "Semantic search for entities by natural language query. Use when you know what you're looking for conceptually but not by exact name. Falls back to substring matching.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Natural language search query"},
                    "limit": {"type": "integer", "description": "Max results (default 10)"}
                },
                "required": ["query"]
            }),
        },
        McpTool {
            name: "aivcs_commit".into(),
            description: "Full commit pipeline: create entity with ADR, tests, and implementation. Use when work is complete and ready for permanent record. Set author to attribute who requested the work.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "entityName": {"type": "string"},
                    "type": {"type": "string", "description": "feature, bugfix, refactor, typo, test, docs"},
                    "context": {"type": "string"},
                    "acceptance_criteria": {"type": "array", "items": {"type": "string"}},
                    "testProves": {"type": "array", "items": {"type": "string"}},
                    "implementationSource": {"type": "string"},
                    "file_path": {"type": "string"},
                    "root_cause": {"type": "string", "description": "Required for bugfix type"},
                    "author": {"type": "string", "description": "Who instigated this work (e.g. the human who asked the agent)"}
                },
                "required": ["entityName", "type", "acceptance_criteria", "testProves", "implementationSource"]
            }),
        },
        McpTool {
            name: "aivcs_patch".into(),
            description: "Update entity source in an exploration chain. Use for iterative development — patches are tracked and can be rolled back with aivcs_abandon. Lightweight alternative to full commit.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "entityName": {"type": "string"},
                    "source": {"type": "string"},
                    "file_path": {"type": "string"},
                    "chain_id": {"type": "string", "description": "Existing chain ID, or omit to create new exploration chain"}
                },
                "required": ["entityName", "source"]
            }),
        },
        McpTool {
            name: "aivcs_whatIf".into(),
            description: "Impact analysis: what breaks if this entity changes? Use BEFORE committing to understand blast radius. Returns affected entities, breaking changes, and risk score.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "entityName": {"type": "string"},
                    "proposedSource": {"type": "string"},
                    "includeTransitive": {"type": "boolean", "default": true},
                    "maxDepth": {"type": "integer", "default": 3}
                },
                "required": ["entityName", "proposedSource"]
            }),
        },
        McpTool {
            name: "aivcs_status".into(),
            description: "Project health dashboard: entity counts by state, active chains, file drift. Use to understand overall project state before starting work.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        },
        McpTool {
            name: "aivcs_render".into(),
            description: "Render a file from the entity graph to disk. Use when external tools (compiler, test runner) need filesystem access. Set materialize: true to write to disk.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "file_path": {"type": "string"},
                    "materialize": {"type": "boolean", "default": false}
                },
                "required": ["file_path"]
            }),
        },
        McpTool {
            name: "aivcs_abandon".into(),
            description: "Abandon an exploration chain, rolling back all patches to pre-chain state. Use when an approach isn't working and you want a clean slate.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "chain_id": {"type": "string"}
                },
                "required": ["chain_id"]
            }),
        },
        McpTool {
            name: "aivcs_history".into(),
            description: "View entity change history — snapshots, chains, and diffs over time. Use to understand how an entity evolved and why changes were made.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "entityName": {"type": "string"},
                    "limit": {"type": "integer", "default": 10}
                },
                "required": ["entityName"]
            }),
        },
        McpTool {
            name: "aivcs_entity".into(),
            description: "CRUD operations on entities: create, update, rename, deprecate, delete. Set intent to capture designer motivation (why this entity exists). Intent is distinct from source (what) and ADR (how).".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["create", "update", "rename", "deprecate", "delete"]},
                    "name": {"type": "string"},
                    "kind": {"type": "string"},
                    "newName": {"type": "string", "description": "For rename action"},
                    "source": {"type": "string", "description": "For create/update"},
                    "file_path": {"type": "string"},
                    "intent": {"type": "string", "description": "Designer's motivation — why this entity exists, what problem it solves. Context beyond what the source code reveals."}
                },
                "required": ["action", "name"]
            }),
        },
        McpTool {
            name: "aivcs_relate".into(),
            description: "Create or delete a relationship between entities. Use to add semantic relationships that ingest can't infer: TestedBy, Documents, Calls. Also use to manually add Implements/Extends when onboarding.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["create", "delete"], "description": "Whether to create or delete the relationship"},
                    "from": {"type": "string", "description": "Source entity name"},
                    "to": {"type": "string", "description": "Target entity name"},
                    "type": {"type": "string", "description": "Relationship type: calls, implements, extends, tested_by, contains, imports, documents, exports, consumes, produces, throws, defines, generic_of, type_param, union_of, intersection_of, field_of"},
                    "ordinal": {"type": "integer", "default": 0, "description": "Ordering for multiple relationships of the same type"},
                    "metadata": {"type": "object", "description": "Optional JSON metadata for the relationship"}
                },
                "required": ["action", "from", "to", "type"]
            }),
        },
        McpTool {
            name: "aivcs_relationships".into(),
            description: "Query all relationships for an entity. Returns both inbound and outbound edges. Use to understand an entity's connections before making changes.".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Entity name"},
                    "direction": {"type": "string", "enum": ["from", "to", "both"], "default": "both", "description": "Filter by direction: from (outbound), to (inbound), or both"}
                },
                "required": ["name"]
            }),
        },
    ]
}

// ================================================================
// Server state
// ================================================================

struct McpServer {
    storage: Box<dyn Storage>,
    project_root: PathBuf,
}

impl McpServer {
    async fn new(db_path: &str) -> anyhow::Result<Self> {
        let db_path = std::path::Path::new(db_path);
        let project_root = db_path
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(std::path::Path::new("."))
            .to_path_buf();

        // Try loading config to determine backend
        let storage: Box<dyn Storage> = match aivcs_core::config::AivcsConfig::load(&project_root) {
            Ok(cfg) if cfg.is_postgresql() => {
                let connection = std::env::var("AIVCS_PG_URL")
                    .ok()
                    .or(cfg.storage.connection)
                    .ok_or_else(|| anyhow::anyhow!("PostgreSQL backend requires connection string"))?;

                #[cfg(feature = "postgresql")]
                {
                    Box::new(aivcs_core::storage::PostgresStorage::connect_with_schema(
                        &connection,
                        &cfg.storage.schema,
                    ).await?)
                }
                #[cfg(not(feature = "postgresql"))]
                {
                    let _ = connection;
                    anyhow::bail!("PostgreSQL backend requires the 'postgresql' feature");
                }
            }
            _ => {
                Box::new(SqliteStorage::open(db_path).await?)
            }
        };

        Ok(Self {
            storage,
            project_root,
        })
    }
}

// ================================================================
// Tool dispatch
// ================================================================

async fn handle_tool_call(server: &McpServer, name: &str, args: &Value) -> McpToolResult {
    match dispatch_tool(server, name, args).await {
        Ok(result) => McpToolResult {
            content: vec![McpContent {
                content_type: "text".into(),
                text: serde_json::to_string_pretty(&result).unwrap_or_default(),
            }],
            is_error: None,
        },
        Err(e) => McpToolResult {
            content: vec![McpContent {
                content_type: "text".into(),
                text: format!("Error: {}", e),
            }],
            is_error: Some(true),
        },
    }
}

async fn dispatch_tool(
    server: &McpServer,
    name: &str,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    match name {
        "aivcs_get" => tool_get(server, args).await,
        "aivcs_list" => tool_list(server, args).await,
        "aivcs_search" => tool_search(server, args).await,
        "aivcs_status" => tool_status(server).await,
        "aivcs_whatIf" => tool_whatif(server, args).await,
        "aivcs_commit" => tool_commit(server, args).await,
        "aivcs_patch" => tool_patch(server, args).await,
        "aivcs_abandon" => tool_abandon(server, args).await,
        "aivcs_history" => tool_history(server, args).await,
        "aivcs_render" => tool_render(server, args).await,
        "aivcs_entity" => tool_entity(server, args).await,
        "aivcs_relate" => tool_relate(server, args).await,
        "aivcs_relationships" => tool_relationships(server, args).await,
        _ => Err(aivcs_core::error::AivcsError::ValidationFailed(format!(
            "unknown tool: {}",
            name
        ))),
    }
}

async fn tool_get(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["name"].as_str().unwrap_or("");
    let include: Vec<&str> = args["include"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();

    let entity = match server.storage.get_entity_by_name(name, None).await? {
        Some(e) => Some(e),
        None => server.storage.get_entity(name).await.ok().flatten(),
    };

    let entity = entity.ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let mut obj = serde_json::json!({
        "id": entity.id,
        "name": entity.name,
        "kind": entity.kind.as_str(),
        "state": entity.state.as_str(),
        "file_path": entity.file_path,
        "intent": entity.intent,
    });

    if include.contains(&"source") {
        obj["source"] = serde_json::json!(entity.source);
    }

    if include.contains(&"relationships") {
        let from = server.storage.get_relationships_from(&entity.id).await?;
        let to = server.storage.get_relationships_to(&entity.id).await?;
        obj["relationships_from"] = serde_json::to_value(&from)
            .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))?;
        obj["relationships_to"] = serde_json::to_value(&to)
            .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))?;
    }

    Ok(obj)
}

async fn tool_list(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let kind = args["kind"].as_str().and_then(EntityKind::from_str);
    let state = args["state"].as_str().and_then(EntityState::from_str);
    let limit = args["limit"].as_u64().unwrap_or(50) as usize;

    let mut entities = server.storage.list_entities(kind, state, None).await?;
    entities.truncate(limit);

    let items: Vec<Value> = entities
        .iter()
        .map(|e| {
            serde_json::json!({
                "name": e.name,
                "kind": e.kind.as_str(),
                "state": e.state.as_str(),
                "file_path": e.file_path,
                "intent": e.intent,
            })
        })
        .collect();

    Ok(serde_json::json!({"entities": items, "count": items.len()}))
}

async fn tool_search(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let query = args["query"].as_str().unwrap_or("");
    let limit = args["limit"].as_u64().unwrap_or(10) as usize;

    // Try semantic search first
    let backend = MockEmbedding::new(384);
    let search = SemanticSearch::new(&server.storage, &backend);
    let results = search.search(query, limit).await?;

    if !results.is_empty() {
        let items: Vec<Value> = results
            .iter()
            .map(|r| {
                serde_json::json!({
                    "name": r.entity.name,
                    "kind": r.entity.kind.as_str(),
                    "state": r.entity.state.as_str(),
                    "score": r.score,
                    "file_path": r.entity.file_path,
                })
            })
            .collect();
        return Ok(serde_json::json!({"results": items, "method": "semantic"}));
    }

    // Fallback: substring match on entity names
    let all = server.storage.list_entities(None, None, None).await?;
    let query_lower = query.to_lowercase();
    let matched: Vec<Value> = all
        .iter()
        .filter(|e| e.name.to_lowercase().contains(&query_lower))
        .take(limit)
        .map(|e| {
            serde_json::json!({
                "name": e.name,
                "kind": e.kind.as_str(),
                "state": e.state.as_str(),
                "file_path": e.file_path,
            })
        })
        .collect();

    Ok(serde_json::json!({"results": matched, "method": "substring"}))
}

async fn tool_status(
    server: &McpServer,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let entities = server.storage.list_entities(None, None, None).await?;
    let chains = server.storage.list_chains(None, None).await?;
    let version = server.storage.get_version().await?;
    let embeddings = server.storage.count_embeddings().await?;

    Ok(serde_json::json!({
        "version": version,
        "entities": {
            "total": entities.len(),
            "implemented": entities.iter().filter(|e| e.state == EntityState::Implemented).count(),
            "defined": entities.iter().filter(|e| e.state == EntityState::Defined).count(),
        },
        "chains": {
            "total": chains.len(),
            "in_flight": chains.iter().filter(|c| !c.phase.is_terminal()).count(),
        },
        "embeddings": embeddings,
    }))
}

async fn tool_whatif(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["entityName"].as_str().unwrap_or("");
    let source = args["proposedSource"].as_str().unwrap_or("");
    let transitive = args["includeTransitive"].as_bool().unwrap_or(true);
    let max_depth = args["maxDepth"].as_u64().unwrap_or(3) as u32;

    let entity = server
        .storage
        .get_entity_by_name(name, None).await?
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let analysis = WhatIfAnalysis::new(&server.storage);
    let parser = TypeScriptParser;
    let result = analysis.analyze(&entity.id, source, &parser, transitive, max_depth).await?;

    serde_json::to_value(&result)
        .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))
}

async fn tool_commit(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let entity_name = args["entityName"].as_str().unwrap_or("");
    let adr_type_str = args["type"].as_str().unwrap_or("feature");
    let context = args["context"].as_str().map(|s| s.to_string());
    let acceptance_criteria: Vec<String> = args["acceptance_criteria"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let test_proves: Vec<String> = args["testProves"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let source = args["implementationSource"].as_str().unwrap_or("");
    let file_path = args["file_path"].as_str().map(|s| s.to_string());
    let root_cause = args["root_cause"].as_str().map(|s| s.to_string());

    let author = args["author"].as_str().map(|s| s.to_string());

    let adr_type = AdrType::from_str(adr_type_str)
        .ok_or_else(|| aivcs_core::error::AivcsError::ValidationFailed(format!("invalid type: {}", adr_type_str)))?;

    let pipeline = CommitPipeline::new(&server.storage);
    let parser = TypeScriptParser;

    // BEGIN
    let mut ctx = pipeline.begin(BeginInput {
        chain_type: ChainType::Transaction,
        name: format!("{}: {}", adr_type_str, entity_name),
        author,
    }).await?;

    // DEFINE
    let (_entity, _adr) = pipeline.define(
        &mut ctx,
        DefineInput {
            entity_name: entity_name.to_string(),
            entity_kind: EntityKind::Function,
            adr_type,
            context,
            acceptance_criteria,
            alternatives: None,
            consequences: None,
            root_cause,
            file_path: file_path.clone(),
        },
    ).await?;

    // SPECIFY
    pipeline.specify(&mut ctx, SpecifyInput { test_proves }).await?;

    // IMPLEMENT
    let entity = pipeline.implement(
        &mut ctx,
        ImplementInput {
            source: source.to_string(),
            file_path,
            skip_tests: true,
        },
        &parser,
    ).await?;

    // COMMIT
    let chain = pipeline.commit(&mut ctx).await?;

    Ok(serde_json::json!({
        "status": "committed",
        "chain_id": chain.id,
        "entity_id": entity.id,
        "entity_name": entity.name,
        "version": chain.committed_version,
        "author": chain.author,
    }))
}

async fn tool_patch(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let entity_name = args["entityName"].as_str().unwrap_or("");
    let source = args["source"].as_str().unwrap_or("");
    let file_path = args["file_path"].as_str();
    let chain_id = args["chain_id"].as_str();

    let pipeline = CommitPipeline::new(&server.storage);
    let parser = TypeScriptParser;

    let mut ctx = if let Some(cid) = chain_id {
        // Resume existing chain
        let chain = server
            .storage
            .get_chain(cid).await?
            .ok_or_else(|| aivcs_core::error::AivcsError::ChainNotFound(cid.to_string()))?;
        TransactionContext {
            chain,
            created_entities: Vec::new(),
            created_relationships: Vec::new(),
            created_adr: None,
            original_entities: std::collections::HashMap::new(),
        }
    } else {
        pipeline.begin_exploration(&format!("patch: {}", entity_name)).await?
    };

    let entity = pipeline.exploration_implement(
        &mut ctx,
        entity_name,
        EntityKind::Function,
        source,
        file_path,
        &parser,
    ).await?;

    Ok(serde_json::json!({
        "status": "patched",
        "chain_id": ctx.chain.id,
        "entity_id": entity.id,
        "entity_name": entity.name,
        "state": entity.state.as_str(),
    }))
}

async fn tool_abandon(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let chain_id = args["chain_id"].as_str().unwrap_or("");

    let chain = server
        .storage
        .get_chain(chain_id).await?
        .ok_or_else(|| aivcs_core::error::AivcsError::ChainNotFound(chain_id.to_string()))?;

    let pipeline = CommitPipeline::new(&server.storage);
    let mut ctx = TransactionContext {
        chain,
        created_entities: Vec::new(),
        created_relationships: Vec::new(),
        created_adr: None,
        original_entities: std::collections::HashMap::new(),
    };

    pipeline.abandon(&mut ctx).await?;

    Ok(serde_json::json!({
        "status": "abandoned",
        "chain_id": chain_id,
    }))
}

async fn tool_history(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["entityName"].as_str().unwrap_or("");
    let limit = args["limit"].as_u64().unwrap_or(10) as usize;

    let entity = server
        .storage
        .get_entity_by_name(name, None).await?
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let mut snapshots = server.storage.get_entity_snapshots(&entity.id).await?;
    snapshots.truncate(limit);

    let items: Vec<Value> = snapshots
        .iter()
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "chain_id": s.chain_id,
                "state": s.state.as_str(),
                "snapshot_at": s.snapshot_at,
                "has_source": s.source.is_some(),
            })
        })
        .collect();

    Ok(serde_json::json!({
        "entity": entity.name,
        "snapshots": items,
        "total": items.len(),
    }))
}

async fn tool_render(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let file_path = args["file_path"].as_str().unwrap_or("");
    let materialize = args["materialize"].as_bool().unwrap_or(false);

    let renderer = TypeScriptRenderer;
    let mgr = SnapshotManager::new(&server.storage, &server.project_root);

    let existing = server.storage.get_file_snapshot(file_path).await?;
    let preamble = existing.as_ref().and_then(|s| s.preamble.as_deref());

    let snapshot = mgr.render_file(file_path, &renderer, preamble, &[]).await?;

    if materialize {
        mgr.materialize(file_path).await?;
    }

    Ok(serde_json::json!({
        "file_path": snapshot.file_path,
        "hash": snapshot.hash,
        "content": snapshot.content,
        "materialized": materialize,
    }))
}

async fn tool_entity(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let action = args["action"].as_str().unwrap_or("");
    let name = args["name"].as_str().unwrap_or("");

    match action {
        "create" => {
            let kind_str = args["kind"].as_str().unwrap_or("function");
            let kind = EntityKind::from_str(kind_str)
                .ok_or_else(|| aivcs_core::error::AivcsError::ValidationFailed(format!("invalid kind: {}", kind_str)))?;
            let source = args["source"].as_str().map(|s| s.to_string());
            let file_path = args["file_path"].as_str().map(|s| s.to_string());
            let intent = args["intent"].as_str().map(|s| s.to_string());

            let entity = server.storage.create_entity(EntityInput {
                name: name.to_string(),
                kind,
                parent_id: None,
                source,
                file_path,
                version_ns: None,
                intent,
            }).await?;

            Ok(serde_json::json!({"action": "created", "entity": {"id": entity.id, "name": entity.name}}))
        }
        "update" => {
            let entity = server.storage.get_entity_by_name(name, None).await?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

            let mut updates = EntityUpdate::default();

            if let Some(source) = args["source"].as_str() {
                updates.source = Some(Some(source.to_string()));
            }
            if let Some(fp) = args["file_path"].as_str() {
                updates.file_path = Some(Some(fp.to_string()));
            }
            if let Some(intent) = args["intent"].as_str() {
                updates.intent = Some(Some(intent.to_string()));
            }
            if let Some(kind_str) = args["kind"].as_str() {
                if let Some(kind) = EntityKind::from_str(kind_str) {
                    updates.kind = Some(kind);
                }
            }

            let updated = server.storage.update_entity(&entity.id, updates).await?;

            Ok(serde_json::json!({
                "action": "updated",
                "entity": {
                    "id": updated.id,
                    "name": updated.name,
                    "kind": updated.kind.as_str(),
                    "intent": updated.intent,
                }
            }))
        }
        "rename" => {
            let new_name = args["newName"].as_str().unwrap_or("");
            let entity = server.storage.get_entity_by_name(name, None).await?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;
            server.storage.update_entity(&entity.id, EntityUpdate {
                name: Some(new_name.to_string()),
                ..Default::default()
            }).await?;
            Ok(serde_json::json!({"action": "renamed", "from": name, "to": new_name}))
        }
        "deprecate" => {
            let entity = server.storage.get_entity_by_name(name, None).await?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;
            server.storage.update_entity(&entity.id, EntityUpdate {
                state: Some(EntityState::Deprecated),
                ..Default::default()
            }).await?;
            Ok(serde_json::json!({"action": "deprecated", "name": name}))
        }
        "delete" => {
            let entity = server.storage.get_entity_by_name(name, None).await?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;
            server.storage.delete_entity(&entity.id).await?;
            Ok(serde_json::json!({"action": "deleted", "name": name}))
        }
        _ => Err(aivcs_core::error::AivcsError::ValidationFailed(format!("unknown action: {}", action))),
    }
}

async fn tool_relate(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let action = args["action"].as_str().unwrap_or("");
    let from_name = args["from"].as_str().unwrap_or("");
    let to_name = args["to"].as_str().unwrap_or("");
    let rel_type_str = args["type"].as_str().unwrap_or("");
    let ordinal = args["ordinal"].as_i64().unwrap_or(0) as i32;
    let metadata = args.get("metadata").and_then(|v| {
        if v.is_null() { None } else { Some(v.clone()) }
    });

    let rel_type = RelationshipType::from_str(rel_type_str)
        .ok_or_else(|| aivcs_core::error::AivcsError::ValidationFailed(
            format!("invalid relationship type: {}", rel_type_str),
        ))?;

    let from_entity = server.storage.get_entity_by_name(from_name, None).await?
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(from_name.to_string()))?;
    let to_entity = server.storage.get_entity_by_name(to_name, None).await?
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(to_name.to_string()))?;

    match action {
        "create" => {
            server.storage.create_relationship(&Relationship {
                from_id: from_entity.id.clone(),
                to_id: to_entity.id.clone(),
                rel_type,
                ordinal,
                metadata,
            }).await?;
            Ok(serde_json::json!({
                "action": "created",
                "from": from_name,
                "to": to_name,
                "type": rel_type_str,
            }))
        }
        "delete" => {
            let deleted = server.storage.delete_relationship(
                &from_entity.id,
                &to_entity.id,
                rel_type,
                ordinal,
            ).await?;
            Ok(serde_json::json!({
                "action": "deleted",
                "from": from_name,
                "to": to_name,
                "type": rel_type_str,
                "found": deleted,
            }))
        }
        _ => Err(aivcs_core::error::AivcsError::ValidationFailed(
            format!("unknown action: {} (expected create or delete)", action),
        )),
    }
}

async fn tool_relationships(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["name"].as_str().unwrap_or("");
    let direction = args["direction"].as_str().unwrap_or("both");

    let entity = match server.storage.get_entity_by_name(name, None).await? {
        Some(e) => Some(e),
        None => server.storage.get_entity(name).await.ok().flatten(),
    };

    let entity = entity.ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let mut result = serde_json::json!({"entity": entity.name});

    if direction == "from" || direction == "both" {
        let from = server.storage.get_relationships_from(&entity.id).await?;
        result["from"] = serde_json::to_value(&from)
            .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))?;
    }

    if direction == "to" || direction == "both" {
        let to = server.storage.get_relationships_to(&entity.id).await?;
        result["to"] = serde_json::to_value(&to)
            .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))?;
    }

    Ok(result)
}

// ================================================================
// Prompt definitions
// ================================================================

fn prompt_definitions() -> Vec<McpPrompt> {
    vec![
        McpPrompt {
            name: "onboard_project".into(),
            description: "Full onboarding playbook for importing an existing codebase into AI-VCS. Covers structural import, intent enrichment, relationship validation, chain grouping, ADR generation, and commit ordering.".into(),
            arguments: None,
        },
        McpPrompt {
            name: "develop_feature".into(),
            description: "Standard development workflow guide for implementing features, fixing bugs, and making changes within AI-VCS.".into(),
            arguments: None,
        },
    ]
}

fn get_prompt_content(name: &str) -> Option<String> {
    match name {
        "onboard_project" => Some(PROMPT_ONBOARD_PROJECT.to_string()),
        "develop_feature" => Some(PROMPT_DEVELOP_FEATURE.to_string()),
        _ => None,
    }
}

const PROMPT_ONBOARD_PROJECT: &str = r#"# AI-VCS Project Onboarding Playbook

You are onboarding an existing codebase into AI-VCS. The goal is to make it look like it was built here from day one — with entities, relationships, intent, chains, and ADRs.

## Phase 1: Structural Import

Run `aivcs ingest --recursive` on the source directory. This creates:
- Module entities for each file
- Code entities (functions, classes, types, interfaces)
- Contains relationships (module→entity, class→method)
- Exports relationships (module→exported entity)
- Imports relationships (cross-file, with source path metadata)
- DataFlow relationships (Consumes, Produces, Throws, Defines)

After ingest, run `aivcs_status()` to verify entity counts and check for errors.

## Phase 2: Intent Enrichment

Walk each entity and write an `intent` field. Intent captures WHY the entity exists — the designer's motivation, not what the code does.

**Prioritize high-connectivity entities first** (most relationships = most impact on understanding).

Strategy:
1. `aivcs_list({ kind: "function" })` to get all functions
2. For each entity: `aivcs_get({ name: "...", include: ["source", "relationships"] })`
3. Read the source + relationships to understand purpose
4. `aivcs_entity({ action: "update", name: "...", intent: "..." })`

**Good intent examples:**
- "Rate-limit API endpoints to prevent abuse and ensure fair resource allocation across tenants"
- "Validate user input at the API boundary before it reaches the domain layer, fail fast with clear error messages"
- "Abstract database access behind a repository interface so storage backend can be swapped without touching business logic"

**Bad intent examples (avoid these):**
- "This function does rate limiting" (restates the name)
- "Handles user validation" (too vague, no WHY)
- "Called by the auth module" (describes relationship, not purpose)

## Phase 3: Relationship Validation

Review auto-extracted relationships. Add semantic relationships that tree-sitter can't infer:

1. **TestedBy**: Link test entities to the entities they test
   `aivcs_relate({ action: "create", from: "auth.login", to: "auth.loginTest", type: "tested_by" })`

2. **Documents**: Link documentation entities to what they document
   `aivcs_relate({ action: "create", from: "docs.authGuide", to: "auth.login", type: "documents" })`

3. **Calls**: Add function call relationships not captured by static analysis
   `aivcs_relate({ action: "create", from: "routes.authHandler", to: "auth.login", type: "calls" })`

4. **Implements/Extends**: Add class hierarchy relationships
   `aivcs_relate({ action: "create", from: "AdminUser", to: "User", type: "extends" })`

## Phase 4: Chain Grouping

Group entities into logical transaction chains based on functional cohesion:
- Auth subsystem (login, logout, session management, OAuth)
- Data layer (repositories, models, migrations)
- API routes (handlers, middleware, validation)
- Infrastructure (config, logging, monitoring)

Each group becomes a chain that gets committed together.

## Phase 5: ADR Generation

For each chain, write an ADR capturing:
- **Context**: Why this subsystem exists, what problem it solves
- **Decision**: The approach taken and key design choices
- **Alternatives considered**: What else was evaluated
- **Consequences**: Trade-offs, constraints, future implications

## Phase 6: Commit

Commit chains in dependency order — foundation first, consumers last:
1. Types and interfaces (no dependencies)
2. Data layer (depends on types)
3. Business logic (depends on data layer)
4. API routes (depends on business logic)
5. Tests (depends on everything)

For each chain:
```
aivcs_commit({
  entityName: "...",
  type: "feature",
  author: "<who requested this onboarding>",
  context: "...",
  acceptance_criteria: [...],
  testSource: "...",
  testProves: [...],
  implementationSource: "..."
})
```

## Quality Checklist

Before marking onboarding complete:
- [ ] All entities have intent set
- [ ] Test entities are linked via TestedBy relationships
- [ ] Class hierarchies have Implements/Extends relationships
- [ ] Each functional area has an ADR
- [ ] Chains are committed in dependency order
- [ ] `aivcs_status()` shows no DEFINED entities (all should be IMPLEMENTED)
"#;

const PROMPT_DEVELOP_FEATURE: &str = r#"# AI-VCS Development Workflow

Standard workflow for implementing features, fixing bugs, and making changes.

## Step 1: Understand Context

Search for relevant entities:
```
aivcs_search({ query: "description of what you're working on" })
```

Get full context on entities you'll modify:
```
aivcs_get({ name: "entity.name", include: ["source", "relationships"] })
```

Check project health:
```
aivcs_status()
```

## Step 2: Impact Analysis

Before making changes, check what would break:
```
aivcs_whatIf({
  entityName: "entity.name",
  proposedSource: "... your proposed change ..."
})
```

Review affected entities and risk score. If risk is high, consider breaking the change into smaller steps.

## Step 3: Iterative Development

Create or patch entities in an exploration chain:
```
// Create new entity
aivcs_entity({
  action: "create",
  name: "module.newFunction",
  kind: "function",
  source: "...",
  intent: "WHY this entity exists"
})

// Or patch existing entity
aivcs_patch({
  entityName: "module.existingFunction",
  source: "... updated source ..."
})
```

Iterate freely — all patches are tracked and can be rolled back.

## Step 4: Set Intent

For every new or significantly changed entity, set intent:
```
aivcs_entity({
  action: "update",
  name: "module.newFunction",
  intent: "Validate webhook signatures to prevent spoofed callbacks from triggering side effects"
})
```

Remember: source is WHAT, ADR is HOW, intent is WHY.

## Step 5: Add Relationships

Add semantic relationships for new entities:
```
aivcs_relate({ action: "create", from: "module.newFunction", to: "module.otherEntity", type: "calls" })
aivcs_relate({ action: "create", from: "module.newFunction", to: "test.newFunctionTest", type: "tested_by" })
```

## Step 6: Commit

When satisfied with the implementation:
```
aivcs_commit({
  entityName: "module.newFunction",
  type: "feature",
  author: "who requested this",
  context: "Why this change was needed",
  acceptance_criteria: [
    "Clear, testable criteria"
  ],
  testSource: "... test code ...",
  testProves: ["criterion substring match"],
  implementationSource: "... final source ..."
})
```

## Workflow Tips

- **Explore before committing**: Use exploration chains to iterate freely
- **whatIf before changing**: Always check impact on shared entities
- **Intent on everything**: Future you (or another agent) will thank you
- **Small chains**: One logical change per chain, not one giant commit
- **Abandon freely**: If an approach isn't working, `aivcs_abandon()` and start fresh
"#;

// ================================================================
// Main loop: stdio JSON-RPC
// ================================================================

#[tokio::main]
async fn main() {
    // Determine DB path from args or environment
    let db_path = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("AIVCS_DB").ok())
        .unwrap_or_else(|| ".aivcs/aivcs.db".to_string());

    let server = match McpServer::new(&db_path).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to initialize: {}", e);
            std::process::exit(1);
        }
    };

    let stdin = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut lines = stdin.lines();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }

        let request: JsonRpcRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let resp = JsonRpcResponse {
                    jsonrpc: "2.0".into(),
                    id: Value::Null,
                    result: None,
                    error: Some(JsonRpcError {
                        code: -32700,
                        message: format!("Parse error: {}", e),
                        data: None,
                    }),
                };
                let output = serde_json::to_string(&resp).unwrap();
                let _ = stdout.write_all(output.as_bytes()).await;
                let _ = stdout.write_all(b"\n").await;
                let _ = stdout.flush().await;
                continue;
            }
        };

        let response = handle_request(&server, &request).await;

        if let Some(resp) = response {
            let output = serde_json::to_string(&resp).unwrap();
            let _ = stdout.write_all(output.as_bytes()).await;
            let _ = stdout.write_all(b"\n").await;
            let _ = stdout.flush().await;
        }
    }
}

async fn handle_request(server: &McpServer, req: &JsonRpcRequest) -> Option<JsonRpcResponse> {
    let id = req.id.clone().unwrap_or(Value::Null);

    match req.method.as_str() {
        "initialize" => Some(JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id,
            result: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {},
                    "prompts": {}
                },
                "serverInfo": {
                    "name": "aivcs-mcp",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            })),
            error: None,
        }),

        "notifications/initialized" => None, // No response for notifications

        "tools/list" => {
            let tools = tool_definitions();
            Some(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(serde_json::json!({"tools": tools})),
                error: None,
            })
        }

        "tools/call" => {
            let params = req.params.as_ref().unwrap_or(&Value::Null);
            let tool_name = params["name"].as_str().unwrap_or("");
            let arguments = params
                .get("arguments")
                .unwrap_or(&Value::Null)
                .clone();

            let tool_result = handle_tool_call(server, tool_name, &arguments).await;

            Some(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(serde_json::to_value(&tool_result).unwrap_or(Value::Null)),
                error: None,
            })
        }

        "prompts/list" => {
            let prompts = prompt_definitions();
            Some(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(serde_json::json!({"prompts": prompts})),
                error: None,
            })
        }

        "prompts/get" => {
            let params = req.params.as_ref().unwrap_or(&Value::Null);
            let prompt_name = params["name"].as_str().unwrap_or("");

            match get_prompt_content(prompt_name) {
                Some(content) => Some(JsonRpcResponse {
                    jsonrpc: "2.0".into(),
                    id,
                    result: Some(serde_json::json!({
                        "messages": [{
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": content
                            }
                        }]
                    })),
                    error: None,
                }),
                None => Some(JsonRpcResponse {
                    jsonrpc: "2.0".into(),
                    id,
                    result: None,
                    error: Some(JsonRpcError {
                        code: -32602,
                        message: format!("Unknown prompt: {}", prompt_name),
                        data: None,
                    }),
                }),
            }
        }

        _ => Some(JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code: -32601,
                message: format!("Method not found: {}", req.method),
                data: None,
            }),
        }),
    }
}
