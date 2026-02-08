use std::path::Path;

use once_cell::sync::Lazy;
use regex::Regex;
use tree_sitter::{Node, Parser};

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::parser::type_string::parse_type_string;
use crate::parser::{module_name_from_path, LanguageParser};

static CALL_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b([a-zA-Z_][a-zA-Z0-9_]*)\s*[:(]").unwrap());

const CALL_EXCLUSIONS: &[&str] = &[
    "if", "else", "for", "while", "loop", "match", "return", "let", "mut", "fn", "pub",
    "struct", "enum", "trait", "impl", "type", "mod", "use", "crate", "self", "super",
    "where", "as", "in", "ref", "move", "async", "await", "unsafe", "extern", "dyn",
    "Some", "None", "Ok", "Err", "true", "false",
];

pub struct RustParser;

impl LanguageParser for RustParser {
    fn parse(&self, source: &str, file_path: &Path) -> Result<ParseResult> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .map_err(|e| AivcsError::ParseError {
                language: "rust".into(),
                message: format!("Failed to set language: {e}"),
            })?;

        let tree = parser.parse(source, None).ok_or_else(|| AivcsError::ParseError {
            language: "rust".into(),
            message: "Failed to parse source".into(),
        })?;

        let module_name = module_name_from_path(file_path);
        let root = tree.root_node();
        let source_bytes = source.as_bytes();

        let mut entities = Vec::new();
        let mut imports = Vec::new();
        let exports = Vec::new(); // Rust uses `pub` visibility, not export statements

        walk_node(root, source_bytes, &module_name, &mut entities, &mut imports);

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

        // Extract impl Trait for Type relationships by analyzing method names
        extract_impl_relationships(&result.entities, &mut relationships);

        ExtractionResult {
            entities: result.entities.clone(),
            types,
            relationships,
        }
    }

    fn language_id(&self) -> &str {
        "rust"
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
) {
    match node.kind() {
        "function_item" => {
            if let Some(e) = extract_function(node, source, module_name) {
                entities.push(e);
            }
        }
        "struct_item" => {
            if let Some(e) = extract_struct(node, source, module_name) {
                entities.push(e);
            }
        }
        "enum_item" => {
            if let Some(e) = extract_enum(node, source, module_name) {
                entities.push(e);
            }
        }
        "trait_item" => {
            extract_trait(node, source, module_name, entities);
            return;
        }
        "impl_item" => {
            extract_impl(node, source, module_name, entities);
            return;
        }
        "type_item" => {
            if let Some(e) = extract_type_alias(node, source, module_name) {
                entities.push(e);
            }
        }
        "macro_definition" => {
            if let Some(e) = extract_macro(node, source, module_name) {
                entities.push(e);
            }
        }
        "use_declaration" => {
            if let Some(imp) = extract_use(node, source) {
                imports.push(imp);
            }
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_node(child, source, module_name, entities, imports);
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

fn extract_struct(node: Node, source: &[u8], module_name: &str) -> Option<ParsedEntity> {
    let name_node = node.child_by_field_name("name")?;
    let struct_name = node_text(name_node, source);
    let qualified = format!("{module_name}.{struct_name}");

    Some(ParsedEntity {
        name: qualified,
        kind: EntityKind::Type,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: Some(TypeDefinition {
            name: struct_name,
            kind: "struct".into(),
            source: node_text(node, source),
        }),
        children: Vec::new(),
        implements: Vec::new(),
        extends: Vec::new(),
    })
}

fn extract_enum(node: Node, source: &[u8], module_name: &str) -> Option<ParsedEntity> {
    let name_node = node.child_by_field_name("name")?;
    let enum_name = node_text(name_node, source);
    let qualified = format!("{module_name}.{enum_name}");

    Some(ParsedEntity {
        name: qualified,
        kind: EntityKind::Type,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: Some(TypeDefinition {
            name: enum_name,
            kind: "enum".into(),
            source: node_text(node, source),
        }),
        children: Vec::new(),
        implements: Vec::new(),
        extends: Vec::new(),
    })
}

fn extract_trait(
    node: Node,
    source: &[u8],
    module_name: &str,
    entities: &mut Vec<ParsedEntity>,
) {
    let name_node = match node.child_by_field_name("name") {
        Some(n) => n,
        None => return,
    };
    let trait_name = node_text(name_node, source);
    let qualified = format!("{module_name}.{trait_name}");

    let mut children = Vec::new();

    // Extract methods from trait body
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            if child.kind() == "function_item" || child.kind() == "function_signature_item" {
                if let Some(method_name_node) = child.child_by_field_name("name") {
                    let method_name = node_text(method_name_node, source);
                    let qualified_method = format!("{qualified}.{method_name}");
                    let signature = extract_function_signature(child, source);

                    children.push(ParsedEntity {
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
                    });
                }
            }
        }
    }

    // Extract supertrait bounds (trait Foo: Bar + Baz)
    let mut extends = Vec::new();

    // Look for trait_bounds in children
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "trait_bounds" {
            let mut bounds_cursor = child.walk();
            for bound_child in child.children(&mut bounds_cursor) {
                if bound_child.kind() == "type_identifier" {
                    extends.push(node_text(bound_child, source));
                }
            }
        }
    }

    // Add methods as top-level entities too
    for child in &children {
        entities.push(child.clone());
    }

    entities.push(ParsedEntity {
        name: qualified,
        kind: EntityKind::Class, // Traits map to Class kind (closest semantic equivalent)
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: Some(TypeDefinition {
            name: trait_name,
            kind: "trait".into(),
            source: node_text(node, source),
        }),
        children,
        implements: Vec::new(),
        extends,
    });
}

fn extract_impl(
    node: Node,
    source: &[u8],
    module_name: &str,
    entities: &mut Vec<ParsedEntity>,
) {
    // Get the type being implemented
    let type_node = match node.child_by_field_name("type") {
        Some(n) => n,
        None => return,
    };
    let type_name = node_text(type_node, source);

    // Check if this is a trait impl (impl Trait for Type)
    let trait_node = node.child_by_field_name("trait");
    let qualified_base = if let Some(trait_n) = trait_node {
        let trait_name = node_text(trait_n, source);
        format!("{module_name}.{type_name}::{trait_name}")
    } else {
        format!("{module_name}.{type_name}")
    };

    // Extract methods from impl body
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            if child.kind() == "function_item" {
                if let Some(method_name_node) = child.child_by_field_name("name") {
                    let method_name = node_text(method_name_node, source);
                    let qualified_method = format!("{qualified_base}.{method_name}");
                    let signature = extract_function_signature(child, source);

                    entities.push(ParsedEntity {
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
                    });
                }
            }
        }
    }
}

fn extract_type_alias(node: Node, source: &[u8], module_name: &str) -> Option<ParsedEntity> {
    let name_node = node.child_by_field_name("name")?;
    let type_name = node_text(name_node, source);
    let qualified = format!("{module_name}.{type_name}");

    Some(ParsedEntity {
        name: qualified,
        kind: EntityKind::Type,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: Some(TypeDefinition {
            name: type_name,
            kind: "type".into(),
            source: node_text(node, source),
        }),
        children: Vec::new(),
        implements: Vec::new(),
        extends: Vec::new(),
    })
}

fn extract_macro(node: Node, source: &[u8], module_name: &str) -> Option<ParsedEntity> {
    let name_node = node.child_by_field_name("name")?;
    let macro_name = node_text(name_node, source);
    let qualified = format!("{module_name}.{macro_name}");

    Some(ParsedEntity {
        name: qualified,
        kind: EntityKind::Macro,
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        source: node_text(node, source),
        signature: None,
        type_definition: None,
        children: Vec::new(),
        implements: Vec::new(),
        extends: Vec::new(),
    })
}

// ================================================================
// Signature Extraction
// ================================================================

fn extract_function_signature(node: Node, source: &[u8]) -> FunctionSignature {
    let mut parameters = Vec::new();
    let mut return_type = None;
    let mut is_async = false;
    let throws = Vec::new(); // Rust uses Result<T, E> instead of throws

    // Check for async
    let node_src = node_text(node, source);
    if node_src.starts_with("async ") || node_src.contains(" async ") {
        is_async = true;
    }

    // Extract parameters
    if let Some(params_node) = node.child_by_field_name("parameters") {
        let mut idx = 0u32;
        let mut cursor = params_node.walk();
        for child in params_node.children(&mut cursor) {
            if child.kind() == "parameter" || child.kind() == "self_parameter" {
                if child.kind() == "self_parameter" {
                    let text = node_text(child, source);
                    let type_name = if text.contains("&mut") {
                        "&mut Self".to_string()
                    } else if text.contains('&') {
                        "&Self".to_string()
                    } else {
                        "Self".to_string()
                    };
                    parameters.push(ParameterInfo {
                        name: "self".into(),
                        type_name,
                        optional: false,
                        index: idx,
                    });
                    idx += 1;
                    continue;
                }

                let param_name = child
                    .child_by_field_name("pattern")
                    .map(|n| node_text(n, source))
                    .unwrap_or_default();

                let type_name = child
                    .child_by_field_name("type")
                    .map(|n| node_text(n, source))
                    .unwrap_or_else(|| "unknown".into());

                let optional = type_name.starts_with("Option<");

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
        }
    }

    // Extract return type
    if let Some(ret_node) = node.child_by_field_name("return_type") {
        let t = node_text(ret_node, source);
        return_type = Some(t.strip_prefix("-> ").unwrap_or(&t).to_string());
    }

    FunctionSignature {
        parameters,
        return_type,
        is_async,
        throws,
    }
}

// ================================================================
// Use Statement Extraction
// ================================================================

fn extract_use(node: Node, source: &[u8]) -> Option<ImportInfo> {
    let text = node_text(node, source);

    // Parse the use path: "use std::collections::HashMap;"
    let path = text
        .strip_prefix("pub ")
        .unwrap_or(&text)
        .strip_prefix("use ")
        .unwrap_or(&text)
        .trim_end_matches(';')
        .trim();

    // Handle "use foo::{A, B, C};" pattern
    if let Some(brace_start) = path.find('{') {
        let base = path[..brace_start].trim_end_matches(':').trim_end_matches(':');
        let inner = &path[brace_start + 1..path.len() - 1];
        let names: Vec<String> = inner
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        Some(ImportInfo {
            source: base.to_string(),
            names,
            is_default: false,
            is_namespace: false,
        })
    } else if path.contains("::*") {
        // Glob import: "use std::collections::*"
        let base = path.trim_end_matches("::*");
        Some(ImportInfo {
            source: base.to_string(),
            names: vec!["*".into()],
            is_default: false,
            is_namespace: true,
        })
    } else {
        // Simple import: "use std::collections::HashMap"
        let parts: Vec<&str> = path.split("::").collect();
        let name = parts.last().unwrap_or(&"").to_string();
        let base = if parts.len() > 1 {
            parts[..parts.len() - 1].join("::")
        } else {
            path.to_string()
        };

        Some(ImportInfo {
            source: base,
            names: vec![name],
            is_default: false,
            is_namespace: false,
        })
    }
}

// ================================================================
// Data Flow Extraction
// ================================================================

/// Extract impl Trait for Type relationships by analyzing method names.
/// Methods from trait impls have names like "module.Type::Trait.method".
/// We create Implements relationships from Type to Trait.
fn extract_impl_relationships(
    entities: &[ParsedEntity],
    relationships: &mut Vec<Relationship>,
) {
    use std::collections::HashSet;
    let mut seen = HashSet::new();

    for entity in entities {
        if entity.kind == EntityKind::Method {
            // Check if name contains "::" indicating a trait impl
            if let Some(double_colon_pos) = entity.name.find("::") {
                // Name format: "module.Type::Trait.method"
                // Extract Type and Trait
                let before_double_colon = &entity.name[..double_colon_pos];
                let after_double_colon = &entity.name[double_colon_pos + 2..];

                // before_double_colon = "module.Type"
                // after_double_colon = "Trait.method"

                if let Some(dot_pos) = after_double_colon.find('.') {
                    let trait_name = &after_double_colon[..dot_pos];

                    // Extract module from before_double_colon
                    let module_path = before_double_colon.rsplitn(2, '.').nth(1).unwrap_or("");
                    let trait_qualified = if module_path.is_empty() {
                        trait_name.to_string()
                    } else {
                        format!("{}.{}", module_path, trait_name)
                    };

                    let key = (before_double_colon.to_string(), trait_qualified.clone());
                    if seen.insert(key) {
                        relationships.push(Relationship {
                            from_id: before_double_colon.to_string(),
                            to_id: trait_qualified,
                            rel_type: RelationshipType::Implements,
                            ordinal: 0,
                            metadata: None,
                        });
                    }
                }
            }
        }
    }
}

fn extract_entity_data_flow(
    entity: &ParsedEntity,
    types: &mut Vec<TypeNode>,
    relationships: &mut Vec<Relationship>,
) {
    if let Some(ref sig) = entity.signature {
        // Consumes: parameter types (skip self)
        for param in &sig.parameters {
            if param.name == "self" {
                continue;
            }
            let type_name = normalize_rust_type(&param.type_name);
            let type_info = parse_type_string(&type_name);
            ensure_type_nodes(&type_info, types);

            relationships.push(Relationship {
                from_id: entity.name.clone(),
                to_id: type_info.base.clone(),
                rel_type: RelationshipType::Consumes,
                ordinal: param.index as i32,
                metadata: Some(serde_json::json!({"param": param.name})),
            });
        }

        // Produces: return type
        if let Some(ref ret) = sig.return_type {
            let type_name = normalize_rust_type(ret);
            let type_info = parse_type_string(&type_name);
            ensure_type_nodes(&type_info, types);

            relationships.push(Relationship {
                from_id: entity.name.clone(),
                to_id: type_info.base.clone(),
                rel_type: RelationshipType::Produces,
                ordinal: 0,
                metadata: None,
            });
        }
    }

    // Defines: struct/enum/trait entities define a type node
    if let Some(ref td) = entity.type_definition {
        let now = chrono::Utc::now().timestamp_millis();
        let type_id = format!("rs:{}", td.name);

        let kind = match td.kind.as_str() {
            "struct" => TypeKind::Defined,
            "enum" => TypeKind::Union,
            "trait" => TypeKind::Structural,
            _ => TypeKind::Defined,
        };

        if !types.iter().any(|t| t.id == type_id) {
            types.push(TypeNode {
                id: type_id.clone(),
                kind,
                language: Some("rust".into()),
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

    // Extends: trait extends supertraits (trait Foo: Bar + Baz)
    for (i, supertrait_name) in entity.extends.iter().enumerate() {
        // Extract module path from entity name
        let module_path = entity.name.rsplitn(2, '.').nth(1).unwrap_or("");
        let target_entity = if module_path.is_empty() {
            supertrait_name.clone()
        } else {
            format!("{}.{}", module_path, supertrait_name)
        };

        relationships.push(Relationship {
            from_id: entity.name.clone(),
            to_id: target_entity,
            rel_type: RelationshipType::Extends,
            ordinal: i as i32,
            metadata: None,
        });
    }

    for child in &entity.children {
        extract_entity_data_flow(child, types, relationships);
    }
}

fn ensure_type_nodes(
    type_info: &crate::parser::type_string::TypeStringInfo,
    types: &mut Vec<TypeNode>,
) {
    let now = chrono::Utc::now().timestamp_millis();

    if !types.iter().any(|t| t.id == type_info.base) {
        let kind = if type_info.is_union {
            TypeKind::Union
        } else if type_info.is_intersection {
            TypeKind::Intersection
        } else if !type_info.params.is_empty() {
            TypeKind::Parameterized
        } else if is_rust_primitive(&type_info.base) {
            TypeKind::Primitive
        } else {
            TypeKind::External
        };

        types.push(TypeNode {
            id: type_info.base.clone(),
            kind,
            language: Some("rust".into()),
            defined_by: None,
            package: None,
            version: None,
            created_at: now,
        });
    }

    for param in &type_info.params {
        if !types.iter().any(|t| t.id == *param) {
            let kind = if is_rust_primitive(param) {
                TypeKind::Primitive
            } else {
                TypeKind::External
            };
            types.push(TypeNode {
                id: param.clone(),
                kind,
                language: Some("rust".into()),
                defined_by: None,
                package: None,
                version: None,
                created_at: now,
            });
        }
    }
}

/// Normalize Rust type syntax for type_string parsing.
/// Strips reference sigils and simplifies common wrappers.
fn normalize_rust_type(t: &str) -> String {
    let t = t.trim();
    // Strip leading & and &mut
    let t = t.strip_prefix("&mut ").unwrap_or(t);
    let t = t.strip_prefix('&').unwrap_or(t);
    t.trim().to_string()
}

fn is_rust_primitive(name: &str) -> bool {
    matches!(
        name,
        "bool"
            | "char"
            | "str"
            | "String"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "f32"
            | "f64"
            | "()"
    )
}

/// Extract function calls from Rust source using regex.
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
