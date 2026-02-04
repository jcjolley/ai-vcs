use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use aivcs_core::embedding::{MockEmbedding, SemanticSearch};
use aivcs_core::graph::WhatIfAnalysis;
use aivcs_core::model::*;
use aivcs_core::parser::TypeScriptParser;
use aivcs_core::pipeline::*;
use aivcs_core::render::{SnapshotManager, TypeScriptRenderer};
use aivcs_core::storage::SqliteStorage;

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

// ================================================================
// Tool definitions
// ================================================================

fn tool_definitions() -> Vec<McpTool> {
    vec![
        McpTool {
            name: "aivcs_get".into(),
            description: "Get a single entity by name or ID with optional context (source, relationships, ADR)".into(),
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
            description: "List entities with optional filters".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "description": "Filter by kind: function, class, type, test, etc."},
                    "state": {"type": "string", "description": "Filter by state: DEFINED, SPECIFIED, IMPLEMENTED, FAILING, DEPRECATED"},
                    "limit": {"type": "integer", "description": "Max results (default 50)"}
                }
            }),
        },
        McpTool {
            name: "aivcs_search".into(),
            description: "Semantic search for entities by natural language query".into(),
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
            description: "Full commit pipeline: create entity with ADR, tests, and implementation".into(),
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
                    "root_cause": {"type": "string", "description": "Required for bugfix type"}
                },
                "required": ["entityName", "type", "acceptance_criteria", "testProves", "implementationSource"]
            }),
        },
        McpTool {
            name: "aivcs_patch".into(),
            description: "Update entity source in an exploration chain (lightweight edit)".into(),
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
            description: "Impact analysis: what breaks if this entity changes?".into(),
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
            description: "Project health: entity counts, active chains, file states, drift".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        },
        McpTool {
            name: "aivcs_render".into(),
            description: "Render a file from the entity graph".into(),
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
            description: "Abandon an exploration chain, rolling back all patches".into(),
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
            description: "View entity change history (snapshots and chains)".into(),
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
            description: "CRUD operations on entities (create, update, rename, deprecate, delete)".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["create", "update", "rename", "deprecate", "delete"]},
                    "name": {"type": "string"},
                    "kind": {"type": "string"},
                    "newName": {"type": "string", "description": "For rename action"},
                    "source": {"type": "string", "description": "For create/update"},
                    "file_path": {"type": "string"}
                },
                "required": ["action", "name"]
            }),
        },
    ]
}

// ================================================================
// Server state
// ================================================================

struct McpServer {
    storage: SqliteStorage,
    project_root: PathBuf,
}

impl McpServer {
    fn new(db_path: &str) -> anyhow::Result<Self> {
        let db_path = std::path::Path::new(db_path);
        let project_root = db_path
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(std::path::Path::new("."))
            .to_path_buf();

        let storage = SqliteStorage::open(db_path)?;
        Ok(Self {
            storage,
            project_root,
        })
    }
}

// ================================================================
// Tool dispatch
// ================================================================

fn handle_tool_call(server: &McpServer, name: &str, args: &Value) -> McpToolResult {
    match dispatch_tool(server, name, args) {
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

fn dispatch_tool(
    server: &McpServer,
    name: &str,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    match name {
        "aivcs_get" => tool_get(server, args),
        "aivcs_list" => tool_list(server, args),
        "aivcs_search" => tool_search(server, args),
        "aivcs_status" => tool_status(server),
        "aivcs_whatIf" => tool_whatif(server, args),
        "aivcs_commit" => tool_commit(server, args),
        "aivcs_patch" => tool_patch(server, args),
        "aivcs_abandon" => tool_abandon(server, args),
        "aivcs_history" => tool_history(server, args),
        "aivcs_render" => tool_render(server, args),
        "aivcs_entity" => tool_entity(server, args),
        _ => Err(aivcs_core::error::AivcsError::ValidationFailed(format!(
            "unknown tool: {}",
            name
        ))),
    }
}

fn tool_get(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["name"].as_str().unwrap_or("");
    let include: Vec<&str> = args["include"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();

    let entity = server
        .storage
        .get_entity_by_name(name, None)?
        .or_else(|| server.storage.get_entity(name).ok().flatten())
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let mut obj = serde_json::json!({
        "id": entity.id,
        "name": entity.name,
        "kind": entity.kind.as_str(),
        "state": entity.state.as_str(),
        "file_path": entity.file_path,
    });

    if include.contains(&"source") {
        obj["source"] = serde_json::json!(entity.source);
    }

    if include.contains(&"relationships") {
        let from = server.storage.get_relationships_from(&entity.id)?;
        let to = server.storage.get_relationships_to(&entity.id)?;
        obj["relationships_from"] = serde_json::to_value(&from)
            .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))?;
        obj["relationships_to"] = serde_json::to_value(&to)
            .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))?;
    }

    Ok(obj)
}

fn tool_list(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let kind = args["kind"].as_str().and_then(EntityKind::from_str);
    let state = args["state"].as_str().and_then(EntityState::from_str);
    let limit = args["limit"].as_u64().unwrap_or(50) as usize;

    let mut entities = server.storage.list_entities(kind, state, None)?;
    entities.truncate(limit);

    let items: Vec<Value> = entities
        .iter()
        .map(|e| {
            serde_json::json!({
                "name": e.name,
                "kind": e.kind.as_str(),
                "state": e.state.as_str(),
                "file_path": e.file_path,
            })
        })
        .collect();

    Ok(serde_json::json!({"entities": items, "count": items.len()}))
}

fn tool_search(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let query = args["query"].as_str().unwrap_or("");
    let limit = args["limit"].as_u64().unwrap_or(10) as usize;

    // Try semantic search first
    let backend = MockEmbedding::new(384);
    let search = SemanticSearch::new(&server.storage, &backend);
    let results = search.search(query, limit)?;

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
    let all = server.storage.list_entities(None, None, None)?;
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

fn tool_status(
    server: &McpServer,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let entities = server.storage.list_entities(None, None, None)?;
    let chains = server.storage.list_chains(None, None)?;
    let version = server.storage.get_version()?;
    let embeddings = server.storage.count_embeddings()?;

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

fn tool_whatif(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["entityName"].as_str().unwrap_or("");
    let source = args["proposedSource"].as_str().unwrap_or("");
    let transitive = args["includeTransitive"].as_bool().unwrap_or(true);
    let max_depth = args["maxDepth"].as_u64().unwrap_or(3) as u32;

    let entity = server
        .storage
        .get_entity_by_name(name, None)?
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let analysis = WhatIfAnalysis::new(&server.storage);
    let parser = TypeScriptParser;
    let result = analysis.analyze(&entity.id, source, &parser, transitive, max_depth)?;

    serde_json::to_value(&result)
        .map_err(|e| aivcs_core::error::AivcsError::ValidationFailed(e.to_string()))
}

fn tool_commit(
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

    let adr_type = AdrType::from_str(adr_type_str)
        .ok_or_else(|| aivcs_core::error::AivcsError::ValidationFailed(format!("invalid type: {}", adr_type_str)))?;

    let pipeline = CommitPipeline::new(&server.storage);
    let parser = TypeScriptParser;

    // BEGIN
    let mut ctx = pipeline.begin(BeginInput {
        chain_type: ChainType::Transaction,
        name: format!("{}: {}", adr_type_str, entity_name),
    })?;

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
    )?;

    // SPECIFY
    pipeline.specify(&mut ctx, SpecifyInput { test_proves })?;

    // IMPLEMENT
    let entity = pipeline.implement(
        &mut ctx,
        ImplementInput {
            source: source.to_string(),
            file_path,
            skip_tests: true,
        },
        &parser,
    )?;

    // COMMIT
    let chain = pipeline.commit(&mut ctx)?;

    Ok(serde_json::json!({
        "status": "committed",
        "chain_id": chain.id,
        "entity_id": entity.id,
        "entity_name": entity.name,
        "version": chain.committed_version,
    }))
}

fn tool_patch(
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
            .get_chain(cid)?
            .ok_or_else(|| aivcs_core::error::AivcsError::ChainNotFound(cid.to_string()))?;
        TransactionContext {
            chain,
            created_entities: Vec::new(),
            created_relationships: Vec::new(),
            created_adr: None,
            original_entities: std::collections::HashMap::new(),
        }
    } else {
        pipeline.begin_exploration(&format!("patch: {}", entity_name))?
    };

    let entity = pipeline.exploration_implement(
        &mut ctx,
        entity_name,
        EntityKind::Function,
        source,
        file_path,
        &parser,
    )?;

    Ok(serde_json::json!({
        "status": "patched",
        "chain_id": ctx.chain.id,
        "entity_id": entity.id,
        "entity_name": entity.name,
        "state": entity.state.as_str(),
    }))
}

fn tool_abandon(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let chain_id = args["chain_id"].as_str().unwrap_or("");

    let chain = server
        .storage
        .get_chain(chain_id)?
        .ok_or_else(|| aivcs_core::error::AivcsError::ChainNotFound(chain_id.to_string()))?;

    let pipeline = CommitPipeline::new(&server.storage);
    let mut ctx = TransactionContext {
        chain,
        created_entities: Vec::new(),
        created_relationships: Vec::new(),
        created_adr: None,
        original_entities: std::collections::HashMap::new(),
    };

    pipeline.abandon(&mut ctx)?;

    Ok(serde_json::json!({
        "status": "abandoned",
        "chain_id": chain_id,
    }))
}

fn tool_history(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let name = args["entityName"].as_str().unwrap_or("");
    let limit = args["limit"].as_u64().unwrap_or(10) as usize;

    let entity = server
        .storage
        .get_entity_by_name(name, None)?
        .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;

    let mut snapshots = server.storage.get_entity_snapshots(&entity.id)?;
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

fn tool_render(
    server: &McpServer,
    args: &Value,
) -> Result<Value, aivcs_core::error::AivcsError> {
    let file_path = args["file_path"].as_str().unwrap_or("");
    let materialize = args["materialize"].as_bool().unwrap_or(false);

    let renderer = TypeScriptRenderer;
    let mgr = SnapshotManager::new(&server.storage, &server.project_root);

    let existing = server.storage.get_file_snapshot(file_path)?;
    let preamble = existing.as_ref().and_then(|s| s.preamble.as_deref());

    let snapshot = mgr.render_file(file_path, &renderer, preamble, &[])?;

    if materialize {
        mgr.materialize(file_path)?;
    }

    Ok(serde_json::json!({
        "file_path": snapshot.file_path,
        "hash": snapshot.hash,
        "content": snapshot.content,
        "materialized": materialize,
    }))
}

fn tool_entity(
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

            let entity = server.storage.create_entity(EntityInput {
                name: name.to_string(),
                kind,
                parent_id: None,
                source,
                file_path,
                version_ns: None,
            })?;

            Ok(serde_json::json!({"action": "created", "entity": {"id": entity.id, "name": entity.name}}))
        }
        "rename" => {
            let new_name = args["newName"].as_str().unwrap_or("");
            let entity = server.storage.get_entity_by_name(name, None)?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;
            server.storage.update_entity(&entity.id, EntityUpdate {
                name: Some(new_name.to_string()),
                ..Default::default()
            })?;
            Ok(serde_json::json!({"action": "renamed", "from": name, "to": new_name}))
        }
        "deprecate" => {
            let entity = server.storage.get_entity_by_name(name, None)?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;
            server.storage.update_entity(&entity.id, EntityUpdate {
                state: Some(EntityState::Deprecated),
                ..Default::default()
            })?;
            Ok(serde_json::json!({"action": "deprecated", "name": name}))
        }
        "delete" => {
            let entity = server.storage.get_entity_by_name(name, None)?
                .ok_or_else(|| aivcs_core::error::AivcsError::EntityNotFound(name.to_string()))?;
            server.storage.delete_entity(&entity.id)?;
            Ok(serde_json::json!({"action": "deleted", "name": name}))
        }
        _ => Err(aivcs_core::error::AivcsError::ValidationFailed(format!("unknown action: {}", action))),
    }
}

// ================================================================
// Main loop: stdio JSON-RPC
// ================================================================

fn main() {
    // Determine DB path from args or environment
    let db_path = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("AIVCS_DB").ok())
        .unwrap_or_else(|| ".aivcs/aivcs.db".to_string());

    let server = match McpServer::new(&db_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to initialize: {}", e);
            std::process::exit(1);
        }
    };

    let stdin = io::stdin();
    let stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };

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
                let _ = writeln!(stdout.lock(), "{}", serde_json::to_string(&resp).unwrap());
                continue;
            }
        };

        let response = handle_request(&server, &request);

        if let Some(resp) = response {
            let _ = writeln!(stdout.lock(), "{}", serde_json::to_string(&resp).unwrap());
        }
    }
}

fn handle_request(server: &McpServer, req: &JsonRpcRequest) -> Option<JsonRpcResponse> {
    let id = req.id.clone().unwrap_or(Value::Null);

    match req.method.as_str() {
        "initialize" => Some(JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id,
            result: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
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

            let tool_result = handle_tool_call(server, tool_name, &arguments);

            Some(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(serde_json::to_value(&tool_result).unwrap_or(Value::Null)),
                error: None,
            })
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
