use std::path::Path;

use once_cell::sync::Lazy;
use regex::Regex;
use tree_sitter::{Node, Parser};

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::parser::type_string::parse_type_string;
use crate::parser::{module_name_from_path, LanguageParser};

// Keywords to exclude from call extraction regex
static CALL_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b([a-zA-Z_][a-zA-Z0-9_]*)\s*\(").unwrap());

const CALL_EXCLUSIONS: &[&str] = &[
    "if", "for", "while", "switch", "catch", "function", "return", "throw", "new", "typeof",
    "instanceof", "delete", "void", "await", "import", "export", "from", "as", "class",
    "extends", "implements", "constructor", "super", "this",
];

pub struct TypeScriptParser;

impl LanguageParser for TypeScriptParser {
    fn parse(&self, source: &str, file_path: &Path) -> Result<ParseResult> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .map_err(|e| AivcsError::ParseError {
                language: "typescript".into(),
                message: format!("Failed to set language: {e}"),
            })?;

        let tree = parser.parse(source, None).ok_or_else(|| AivcsError::ParseError {
            language: "typescript".into(),
            message: "Failed to parse source".into(),
        })?;

        let module_name = module_name_from_path(file_path);
        let root = tree.root_node();
        let source_bytes = source.as_bytes();

        let mut entities = Vec::new();
        let mut imports = Vec::new();
        let mut exports = Vec::new();

        walk_node(root, source_bytes, &module_name, &mut entities, &mut imports, &mut exports);

        Ok(ParseResult {
            entities,
            imports,
            exports,
        })
    }

    fn extract_data_flow(&self, result: &ParseResult) -> ExtractionResult {
        let mut types = Vec::new();
        let mut relationships = Vec::new();

        for entity in &result.entities {
            extract_entity_data_flow(entity, &mut types, &mut relationships);
        }

        ExtractionResult {
            entities: result.entities.clone(),
            types,
            relationships,
        }
    }

    fn language_id(&self) -> &str {
        "typescript"
    }
}

// ================================================================
// AST Walking
// ================================================================

fn walk_node(
    node: Node,
    source: &[u8],
    module_name: &str,
    entities: &mut Vec<ParsedEntity>,
    imports: &mut Vec<ImportInfo>,
    exports: &mut Vec<ExportInfo>,
) {
    match node.kind() {
        "function_declaration" => {
            if let Some(e) = extract_function(node, source, module_name) {
                entities.push(e);
            }
        }
        "class_declaration" => {
            extract_class(node, source, module_name, entities);
            return; // Don't recurse — extractClass handles children
        }
        "interface_declaration" | "type_alias_declaration" => {
            if let Some(e) = extract_type_declaration(node, source, module_name) {
                entities.push(e);
            }
        }
        "import_statement" => {
            if let Some(imp) = extract_import(node, source) {
                imports.push(imp);
            }
        }
        "export_statement" => {
            extract_export(node, source, module_name, entities, exports);
            return; // Don't recurse — extractExport handles inner declarations
        }
        "lexical_declaration" | "variable_declaration" => {
            extract_variable_function(node, source, module_name, entities);
        }
        _ => {}
    }

    // Recurse into children
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_node(child, source, module_name, entities, imports, exports);
    }
}

// ================================================================
// Entity Extraction
// ================================================================

fn extract_function(node: Node, source: &[u8], module_name: &str) -> Option<ParsedEntity> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(name_node, source);
    let qualified = format!("{module_name}.{name}");
    let signature = extract_function_signature(node, source);

    Some(ParsedEntity {
        name: qualified,
        kind: EntityKind::Function,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: Some(signature),
        type_definition: None,
        children: Vec::new(),
        implements: Vec::new(),
        extends: Vec::new(),
    })
}

fn extract_class(
    node: Node,
    source: &[u8],
    module_name: &str,
    entities: &mut Vec<ParsedEntity>,
) {
    let name_node = match node.child_by_field_name("name") {
        Some(n) => n,
        None => return,
    };
    let class_name = node_text(name_node, source);
    let qualified_class = format!("{module_name}.{class_name}");

    let mut children = Vec::new();

    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            if child.kind() == "method_definition" {
                if let Some(method_name_node) = child.child_by_field_name("name") {
                    let method_name = node_text(method_name_node, source);
                    let qualified_method = format!("{qualified_class}.{method_name}");
                    let signature = extract_function_signature(child, source);

                    let method = ParsedEntity {
                        name: qualified_method,
                        kind: EntityKind::Method,
                        start_line: child.start_position().row as u32 + 1,
                        end_line: child.end_position().row as u32 + 1,
                        source: node_text(child, source),
                        signature: Some(signature),
                        type_definition: None,
                        children: Vec::new(),
                        implements: Vec::new(),
                        extends: Vec::new(),
                    };
                    children.push(method);
                }
            }
        }
    }

    // Extract implements and extends clauses from heritage clauses
    let mut implements = Vec::new();
    let mut extends = Vec::new();

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "class_heritage" {
            let mut heritage_cursor = child.walk();
            for heritage_child in child.children(&mut heritage_cursor) {
                if heritage_child.kind() == "extends_clause" {
                    // Extract the extended class name
                    let mut extends_cursor = heritage_child.walk();
                    for extends_child in heritage_child.children(&mut extends_cursor) {
                        if extends_child.kind() == "identifier" || extends_child.kind() == "type_identifier" {
                            extends.push(node_text(extends_child, source));
                        }
                    }
                } else if heritage_child.kind() == "implements_clause" {
                    // Extract implemented interface names
                    let mut impl_cursor = heritage_child.walk();
                    for impl_child in heritage_child.children(&mut impl_cursor) {
                        if impl_child.kind() == "type_identifier" || impl_child.kind() == "identifier" {
                            implements.push(node_text(impl_child, source));
                        }
                    }
                }
            }
        }
    }

    // Add methods as top-level entities too (same as prototype)
    for child in &children {
        entities.push(child.clone());
    }

    entities.push(ParsedEntity {
        name: qualified_class,
        kind: EntityKind::Class,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: Some(TypeDefinition {
            name: class_name,
            kind: "class".into(),
            source: node_text(node, source),
        }),
        children,
        implements,
        extends,
    });
}

fn extract_type_declaration(
    node: Node,
    source: &[u8],
    module_name: &str,
) -> Option<ParsedEntity> {
    let name_node = node.child_by_field_name("name")?;
    let type_name = node_text(name_node, source);
    let qualified = format!("{module_name}.{type_name}");

    let kind_str = if node.kind() == "interface_declaration" {
        "interface"
    } else {
        "type"
    };

    Some(ParsedEntity {
        name: qualified,
        kind: EntityKind::Type,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: Some(TypeDefinition {
            name: type_name,
            kind: kind_str.into(),
            source: node_text(node, source),
        }),
        children: Vec::new(),
        implements: Vec::new(),
        extends: Vec::new(),
    })
}

fn extract_variable_function(
    node: Node,
    source: &[u8],
    module_name: &str,
    entities: &mut Vec<ParsedEntity>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "variable_declarator" {
            let name_node = match child.child_by_field_name("name") {
                Some(n) => n,
                None => continue,
            };
            let value_node = match child.child_by_field_name("value") {
                Some(n) => n,
                None => continue,
            };

            if value_node.kind() == "arrow_function" || value_node.kind() == "function_expression" {
                let name = node_text(name_node, source);
                let qualified = format!("{module_name}.{name}");
                let signature = extract_function_signature(value_node, source);

                entities.push(ParsedEntity {
                    name: qualified,
                    kind: EntityKind::Function,
                    start_line: node.start_position().row as u32 + 1,
                    end_line: node.end_position().row as u32 + 1,
                    source: node_text(node, source),
                    signature: Some(signature),
                    type_definition: None,
                    children: Vec::new(),
                    implements: Vec::new(),
                    extends: Vec::new(),
                });
            }
        }
    }
}

// ================================================================
// Signature Extraction
// ================================================================

fn extract_function_signature(node: Node, source: &[u8]) -> FunctionSignature {
    let mut parameters = Vec::new();
    let mut return_type = None;
    let mut is_async = false;
    let throws = extract_throws(node, source);

    // Check for async
    let node_src = node_text(node, source);
    if node_src.starts_with("async ") || node_src.starts_with("async\n") {
        is_async = true;
    }
    // Also check parent for `async` keyword (method definitions)
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "async" {
            is_async = true;
            break;
        }
    }

    // Extract parameters
    if let Some(params_node) = node.child_by_field_name("parameters") {
        let mut idx = 0u32;
        let mut param_cursor = params_node.walk();
        for child in params_node.children(&mut param_cursor) {
            match child.kind() {
                "required_parameter" | "optional_parameter" => {
                    let param_name = child
                        .child_by_field_name("pattern")
                        .or_else(|| child.child_by_field_name("name"))
                        .map(|n| node_text(n, source))
                        .unwrap_or_default();

                    let type_name = child
                        .child_by_field_name("type")
                        .map(|n| {
                            let t = node_text(n, source);
                            t.strip_prefix(": ").unwrap_or(&t).to_string()
                        })
                        .unwrap_or_else(|| "any".into());

                    let optional = child.kind() == "optional_parameter"
                        || node_text(child, source).contains('?');

                    if !param_name.is_empty() {
                        parameters.push(ParameterInfo {
                            name: param_name,
                            type_name,
                            optional,
                            index: idx,
                        });
                        idx += 1;
                    }
                }
                _ => {}
            }
        }
    }

    // Extract return type
    if let Some(ret_node) = node.child_by_field_name("return_type") {
        let t = node_text(ret_node, source);
        return_type = Some(t.strip_prefix(": ").unwrap_or(&t).to_string());
    }

    FunctionSignature {
        parameters,
        return_type,
        is_async,
        throws,
    }
}

fn extract_throws(node: Node, source: &[u8]) -> Vec<String> {
    let mut throws = Vec::new();
    collect_throws(node, source, &mut throws);
    throws
}

fn collect_throws(node: Node, source: &[u8], throws: &mut Vec<String>) {
    if node.kind() == "throw_statement" {
        // Look for `new X(...)` pattern
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "new_expression" {
                if let Some(constructor) = child.child_by_field_name("constructor") {
                    let name = node_text(constructor, source);
                    if !throws.contains(&name) {
                        throws.push(name);
                    }
                }
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_throws(child, source, throws);
    }
}

// ================================================================
// Import/Export Extraction
// ================================================================

fn extract_import(node: Node, source: &[u8]) -> Option<ImportInfo> {
    let source_node = node.child_by_field_name("source")?;
    let import_source = node_text(source_node, source)
        .trim_matches(|c| c == '\'' || c == '"')
        .to_string();

    let mut names = Vec::new();
    let mut is_default = false;
    let mut is_namespace = false;

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "import_clause" {
            let mut clause_cursor = child.walk();
            for clause_child in child.children(&mut clause_cursor) {
                match clause_child.kind() {
                    "identifier" => {
                        // Default import
                        names.push(node_text(clause_child, source));
                        is_default = true;
                    }
                    "named_imports" => {
                        let mut named_cursor = clause_child.walk();
                        for named_child in clause_child.children(&mut named_cursor) {
                            if named_child.kind() == "import_specifier" {
                                if let Some(name_node) = named_child.child_by_field_name("name") {
                                    names.push(node_text(name_node, source));
                                }
                            }
                        }
                    }
                    "namespace_import" => {
                        is_namespace = true;
                        // `import * as X` — the alias is the name
                        let mut ns_cursor = clause_child.walk();
                        for ns_child in clause_child.children(&mut ns_cursor) {
                            if ns_child.kind() == "identifier" {
                                names.push(node_text(ns_child, source));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Some(ImportInfo {
        source: import_source,
        names,
        is_default,
        is_namespace,
    })
}

fn extract_export(
    node: Node,
    source: &[u8],
    module_name: &str,
    entities: &mut Vec<ParsedEntity>,
    exports: &mut Vec<ExportInfo>,
) {
    let mut has_default = false;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "default" {
            has_default = true;
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "function_declaration" => {
                if let Some(e) = extract_function(child, source, module_name) {
                    if let Some(short_name) = e.name.strip_prefix(&format!("{module_name}.")) {
                        exports.push(ExportInfo {
                            name: short_name.to_string(),
                            is_default: has_default,
                        });
                    }
                    entities.push(e);
                }
            }
            "class_declaration" => {
                let name_node = child.child_by_field_name("name");
                if let Some(n) = name_node {
                    exports.push(ExportInfo {
                        name: node_text(n, source),
                        is_default: has_default,
                    });
                }
                extract_class(child, source, module_name, entities);
            }
            "interface_declaration" | "type_alias_declaration" => {
                if let Some(e) = extract_type_declaration(child, source, module_name) {
                    if let Some(short_name) = e.name.strip_prefix(&format!("{module_name}.")) {
                        exports.push(ExportInfo {
                            name: short_name.to_string(),
                            is_default: has_default,
                        });
                    }
                    entities.push(e);
                }
            }
            "lexical_declaration" | "variable_declaration" => {
                let before = entities.len();
                extract_variable_function(child, source, module_name, entities);
                // Record any new entities as exports
                for e in &entities[before..] {
                    if let Some(short_name) = e.name.strip_prefix(&format!("{module_name}.")) {
                        exports.push(ExportInfo {
                            name: short_name.to_string(),
                            is_default: has_default,
                        });
                    }
                }
            }
            "export_clause" => {
                let mut clause_cursor = child.walk();
                for specifier in child.children(&mut clause_cursor) {
                    if specifier.kind() == "export_specifier" {
                        if let Some(name_node) = specifier.child_by_field_name("name") {
                            exports.push(ExportInfo {
                                name: node_text(name_node, source),
                                is_default: false,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

// ================================================================
// Data Flow Extraction
// ================================================================

fn extract_entity_data_flow(
    entity: &ParsedEntity,
    types: &mut Vec<TypeNode>,
    relationships: &mut Vec<Relationship>,
) {
    if let Some(ref sig) = entity.signature {
        // Consumes: parameter types
        for param in &sig.parameters {
            let type_info = parse_type_string(&param.type_name);
            ensure_type_nodes(&type_info, types);

            relationships.push(Relationship {
                from_id: entity.name.clone(), // placeholder — caller resolves to real IDs
                to_id: type_info.base.clone(),
                rel_type: RelationshipType::Consumes,
                ordinal: param.index as i32,
                metadata: Some(serde_json::json!({"param": param.name})),
            });
        }

        // Produces: return type
        if let Some(ref ret) = sig.return_type {
            let type_info = parse_type_string(ret);
            ensure_type_nodes(&type_info, types);

            relationships.push(Relationship {
                from_id: entity.name.clone(),
                to_id: type_info.base.clone(),
                rel_type: RelationshipType::Produces,
                ordinal: 0,
                metadata: None,
            });
        }

        // Throws
        for (i, thrown) in sig.throws.iter().enumerate() {
            let type_info = parse_type_string(thrown);
            ensure_type_nodes(&type_info, types);

            relationships.push(Relationship {
                from_id: entity.name.clone(),
                to_id: type_info.base.clone(),
                rel_type: RelationshipType::Throws,
                ordinal: i as i32,
                metadata: None,
            });
        }
    }

    // Defines: type/interface/class entities define a type node
    if let Some(ref td) = entity.type_definition {
        let now = chrono::Utc::now().timestamp_millis();
        let type_id = format!("ts:{}", td.name);

        let kind = match td.kind.as_str() {
            "interface" => TypeKind::Structural,
            "class" => TypeKind::Defined,
            _ => TypeKind::Defined,
        };

        if !types.iter().any(|t| t.id == type_id) {
            types.push(TypeNode {
                id: type_id.clone(),
                kind,
                language: Some("typescript".into()),
                defined_by: Some(entity.name.clone()),
                package: None,
                version: None,
                created_at: now,
            });
        }

        relationships.push(Relationship {
            from_id: entity.name.clone(),
            to_id: type_id,
            rel_type: RelationshipType::Defines,
            ordinal: 0,
            metadata: None,
        });
    }

    // Implements: class implements interfaces
    for (i, interface_name) in entity.implements.iter().enumerate() {
        // Extract module path from entity name
        let module_path = entity.name.rsplitn(2, '.').nth(1).unwrap_or("");
        let target_entity = if module_path.is_empty() {
            interface_name.clone()
        } else {
            format!("{}.{}", module_path, interface_name)
        };

        relationships.push(Relationship {
            from_id: entity.name.clone(),
            to_id: target_entity,
            rel_type: RelationshipType::Implements,
            ordinal: i as i32,
            metadata: None,
        });
    }

    // Extends: class extends parent class
    for (i, parent_name) in entity.extends.iter().enumerate() {
        // Extract module path from entity name
        let module_path = entity.name.rsplitn(2, '.').nth(1).unwrap_or("");
        let target_entity = if module_path.is_empty() {
            parent_name.clone()
        } else {
            format!("{}.{}", module_path, parent_name)
        };

        relationships.push(Relationship {
            from_id: entity.name.clone(),
            to_id: target_entity,
            rel_type: RelationshipType::Extends,
            ordinal: i as i32,
            metadata: None,
        });
    }

    // Recurse into children
    for child in &entity.children {
        extract_entity_data_flow(child, types, relationships);
    }
}

fn ensure_type_nodes(
    type_info: &crate::parser::type_string::TypeStringInfo,
    types: &mut Vec<TypeNode>,
) {
    let now = chrono::Utc::now().timestamp_millis();

    // Ensure base type exists
    if !types.iter().any(|t| t.id == type_info.base) {
        let kind = if type_info.is_union {
            TypeKind::Union
        } else if type_info.is_intersection {
            TypeKind::Intersection
        } else if !type_info.params.is_empty() {
            TypeKind::Parameterized
        } else if is_primitive(&type_info.base) {
            TypeKind::Primitive
        } else {
            TypeKind::External
        };

        types.push(TypeNode {
            id: type_info.base.clone(),
            kind,
            language: Some("typescript".into()),
            defined_by: None,
            package: None,
            version: None,
            created_at: now,
        });
    }

    // Ensure param types exist
    for param in &type_info.params {
        if !types.iter().any(|t| t.id == *param) {
            let kind = if is_primitive(param) {
                TypeKind::Primitive
            } else {
                TypeKind::External
            };
            types.push(TypeNode {
                id: param.clone(),
                kind,
                language: Some("typescript".into()),
                defined_by: None,
                package: None,
                version: None,
                created_at: now,
            });
        }
    }
}

fn is_primitive(name: &str) -> bool {
    matches!(
        name,
        "string"
            | "number"
            | "boolean"
            | "void"
            | "null"
            | "undefined"
            | "never"
            | "any"
            | "unknown"
            | "bigint"
            | "symbol"
            | "object"
    )
}

/// Extract function calls from source using regex (as per prototype).
/// Returns a list of called function names (deduplicated, keywords excluded).
pub fn extract_calls(source: &str) -> Vec<String> {
    let mut calls = Vec::new();
    for cap in CALL_REGEX.captures_iter(source) {
        let name = &cap[1];
        if !CALL_EXCLUSIONS.contains(&name) && !calls.contains(&name.to_string()) {
            calls.push(name.to_string());
        }
    }
    calls
}

// ================================================================
// Helpers
// ================================================================

fn node_text(node: Node, source: &[u8]) -> String {
    node.utf8_text(source).unwrap_or("").to_string()
}
