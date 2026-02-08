use std::path::Path;

use aivcs_core::model::*;
use aivcs_core::parser::{parse_type_string, LanguageParser, TypeScriptParser};

fn parse(source: &str) -> ParseResult {
    let parser = TypeScriptParser;
    parser
        .parse(source, Path::new("src/test/module.ts"))
        .unwrap()
}

fn parse_with_path(source: &str, path: &str) -> ParseResult {
    let parser = TypeScriptParser;
    parser.parse(source, Path::new(path)).unwrap()
}

// ================================================================
// Function Extraction
// ================================================================

#[test]
fn test_simple_function_declaration() {
    let result = parse(
        r#"
function login(username: string, password: string): boolean {
  return true;
}
"#,
    );

    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "test.module.login");
    assert_eq!(result.entities[0].kind, EntityKind::Function);

    let sig = result.entities[0].signature.as_ref().unwrap();
    assert_eq!(sig.parameters.len(), 2);
    assert_eq!(sig.parameters[0].name, "username");
    assert_eq!(sig.parameters[0].type_name, "string");
    assert_eq!(sig.parameters[1].name, "password");
    assert_eq!(sig.parameters[1].type_name, "string");
    assert_eq!(sig.return_type.as_deref(), Some("boolean"));
}

#[test]
fn test_async_function_with_promise() {
    let result = parse(
        r#"
async function fetchUser(id: string): Promise<User> {
  return await db.find(id);
}
"#,
    );

    assert_eq!(result.entities.len(), 1);
    let sig = result.entities[0].signature.as_ref().unwrap();
    assert!(sig.is_async);
    assert_eq!(sig.return_type.as_deref(), Some("Promise<User>"));
}

#[test]
fn test_optional_parameters() {
    let result = parse(
        r#"
function greet(name: string, greeting?: string): string {
  return greeting ? `${greeting}, ${name}!` : `Hello, ${name}!`;
}
"#,
    );

    let sig = result.entities[0].signature.as_ref().unwrap();
    assert_eq!(sig.parameters.len(), 2);
    assert!(!sig.parameters[0].optional);
    assert!(sig.parameters[1].optional);
}

#[test]
fn test_arrow_function_const() {
    let result = parse(
        r#"
const add = (a: number, b: number): number => a + b;
"#,
    );

    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "test.module.add");
    assert_eq!(result.entities[0].kind, EntityKind::Function);

    let sig = result.entities[0].signature.as_ref().unwrap();
    assert_eq!(sig.parameters.len(), 2);
    assert_eq!(sig.parameters[0].name, "a");
    assert_eq!(sig.parameters[0].type_name, "number");
}

// ================================================================
// Class Extraction
// ================================================================

#[test]
fn test_class_with_methods() {
    let result = parse(
        r#"
class UserService {
  async findById(id: string): Promise<User> {
    return this.repo.find(id);
  }

  async create(data: CreateUserInput): Promise<User> {
    return this.repo.create(data);
  }
}
"#,
    );

    let class_entity = result.entities.iter().find(|e| e.kind == EntityKind::Class);
    let methods: Vec<_> = result
        .entities
        .iter()
        .filter(|e| e.kind == EntityKind::Method)
        .collect();

    assert!(class_entity.is_some());
    assert_eq!(class_entity.unwrap().name, "test.module.UserService");
    assert_eq!(methods.len(), 2);

    let mut method_names: Vec<_> = methods.iter().map(|m| m.name.as_str()).collect();
    method_names.sort();
    assert_eq!(
        method_names,
        vec![
            "test.module.UserService.create",
            "test.module.UserService.findById"
        ]
    );
}

#[test]
fn test_class_children_in_entity() {
    let result = parse(
        r#"
class Foo {
  bar() {}
  baz() {}
}
"#,
    );

    let class_entity = result
        .entities
        .iter()
        .find(|e| e.kind == EntityKind::Class)
        .unwrap();
    assert_eq!(class_entity.children.len(), 2);
}

// ================================================================
// Type Extraction
// ================================================================

#[test]
fn test_interface_declaration() {
    let result = parse(
        r#"
interface User {
  id: string;
  name: string;
  email: string;
}
"#,
    );

    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "test.module.User");
    assert_eq!(result.entities[0].kind, EntityKind::Type);

    let td = result.entities[0].type_definition.as_ref().unwrap();
    assert_eq!(td.kind, "interface");
    assert_eq!(td.name, "User");
}

#[test]
fn test_type_alias() {
    let result = parse(
        r#"
type UserId = string;
"#,
    );

    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "test.module.UserId");
    assert_eq!(result.entities[0].kind, EntityKind::Type);
    assert_eq!(
        result.entities[0].type_definition.as_ref().unwrap().kind,
        "type"
    );
}

// ================================================================
// Throw Extraction
// ================================================================

#[test]
fn test_throw_extraction() {
    let result = parse(
        r#"
function validate(input: string): void {
  if (!input) {
    throw new ValidationError('Input required');
  }
  if (input.length > 100) {
    throw new LengthError('Too long');
  }
}
"#,
    );

    let sig = result.entities[0].signature.as_ref().unwrap();
    assert!(sig.throws.contains(&"ValidationError".to_string()));
    assert!(sig.throws.contains(&"LengthError".to_string()));
}

// ================================================================
// Import Extraction
// ================================================================

#[test]
fn test_named_imports() {
    let result = parse(
        r#"
import { User, Role } from './types';
"#,
    );

    assert_eq!(result.imports.len(), 1);
    assert_eq!(result.imports[0].source, "./types");
    assert!(result.imports[0].names.contains(&"User".to_string()));
    assert!(result.imports[0].names.contains(&"Role".to_string()));
    assert!(!result.imports[0].is_default);
    assert!(!result.imports[0].is_namespace);
}

#[test]
fn test_namespace_import() {
    let result = parse(
        r#"
import * as utils from './utils';
"#,
    );

    assert_eq!(result.imports.len(), 1);
    assert!(result.imports[0].is_namespace);
    assert!(result.imports[0].names.contains(&"utils".to_string()));
}

#[test]
fn test_default_import() {
    let result = parse(
        r#"
import DefaultExport from './default';
"#,
    );

    assert_eq!(result.imports.len(), 1);
    assert!(result.imports[0].is_default);
    assert!(result.imports[0]
        .names
        .contains(&"DefaultExport".to_string()));
}

#[test]
fn test_multiple_import_styles() {
    let result = parse(
        r#"
import { User, Role } from './types';
import * as utils from './utils';
import DefaultExport from './default';
"#,
    );

    assert_eq!(result.imports.len(), 3);
}

// ================================================================
// Export Extraction
// ================================================================

#[test]
fn test_export_function() {
    let result = parse(
        r#"
export function login() {}
"#,
    );

    assert!(result.exports.iter().any(|e| e.name == "login"));
    // Entity should still be extracted
    assert!(result
        .entities
        .iter()
        .any(|e| e.name == "test.module.login"));
}

#[test]
fn test_export_default_class() {
    let result = parse(
        r#"
export default class AuthService {
  login() {}
}
"#,
    );

    let exp = result
        .exports
        .iter()
        .find(|e| e.name == "AuthService")
        .unwrap();
    assert!(exp.is_default);

    // Class should still be extracted with methods
    assert!(result
        .entities
        .iter()
        .any(|e| e.kind == EntityKind::Class));
}

#[test]
fn test_export_clause() {
    let result = parse(
        r#"
function login() {}
function logout() {}
export { login, logout };
"#,
    );

    // Named re-exports should appear
    assert!(result.exports.iter().any(|e| e.name == "login"));
    assert!(result.exports.iter().any(|e| e.name == "logout"));
}

// ================================================================
// Complex Types
// ================================================================

#[test]
fn test_complex_nested_types() {
    let result = parse(
        r#"
function process(data: Map<string, Array<User>>): Promise<Result<User[], Error>> {
  return Promise.resolve({ ok: true, value: [] });
}
"#,
    );

    let sig = result.entities[0].signature.as_ref().unwrap();
    assert_eq!(sig.parameters[0].type_name, "Map<string, Array<User>>");
    assert_eq!(
        sig.return_type.as_deref(),
        Some("Promise<Result<User[], Error>>")
    );
}

// ================================================================
// Module Name Inference
// ================================================================

#[test]
fn test_module_name_from_file_path() {
    let result = parse_with_path(
        "function login() {}",
        "src/auth/login.ts",
    );
    assert_eq!(result.entities[0].name, "auth.login.login");
}

#[test]
fn test_module_name_index_file() {
    let result = parse_with_path(
        "function init() {}",
        "src/auth/index.ts",
    );
    assert_eq!(result.entities[0].name, "auth.init");
}

#[test]
fn test_module_name_nested() {
    let result = parse_with_path(
        "function foo() {}",
        "src/deep/nested/module.ts",
    );
    assert_eq!(result.entities[0].name, "deep.nested.module.foo");
}

// ================================================================
// Data Flow Extraction
// ================================================================

#[test]
fn test_data_flow_extracts_types() {
    let parser = TypeScriptParser;
    let result = parser
        .parse(
            r#"
function login(email: string, password: string): Promise<User> {
  return authenticate(email, password);
}
"#,
            Path::new("src/auth.ts"),
        )
        .unwrap();

    let flow = parser.extract_data_flow(&result);

    // Should have type nodes for: string, Promise, User
    assert!(flow.types.iter().any(|t| t.id == "string"));
    assert!(flow.types.iter().any(|t| t.id == "Promise"));
    assert!(flow.types.iter().any(|t| t.id == "User"));

    // Should have consumes relationships for params
    let consumes: Vec<_> = flow
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Consumes)
        .collect();
    assert_eq!(consumes.len(), 2);

    // Should have produces relationship for return type
    let produces: Vec<_> = flow
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Produces)
        .collect();
    assert_eq!(produces.len(), 1);
    assert_eq!(produces[0].to_id, "Promise");
}

#[test]
fn test_data_flow_throws() {
    let parser = TypeScriptParser;
    let result = parser
        .parse(
            r#"
function validate(input: string): void {
  if (!input) throw new ValidationError("bad");
}
"#,
            Path::new("src/validate.ts"),
        )
        .unwrap();

    let flow = parser.extract_data_flow(&result);

    let throws: Vec<_> = flow
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Throws)
        .collect();
    assert_eq!(throws.len(), 1);
    assert_eq!(throws[0].to_id, "ValidationError");
}

#[test]
fn test_data_flow_defines() {
    let parser = TypeScriptParser;
    let result = parser
        .parse(
            r#"
interface User {
  id: string;
  name: string;
}
"#,
            Path::new("src/types.ts"),
        )
        .unwrap();

    let flow = parser.extract_data_flow(&result);

    let defines: Vec<_> = flow
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Defines)
        .collect();
    assert_eq!(defines.len(), 1);
    assert_eq!(defines[0].to_id, "ts:User");

    // The type node should reference back to the entity
    let user_type = flow.types.iter().find(|t| t.id == "ts:User").unwrap();
    assert_eq!(user_type.defined_by.as_deref(), Some("types.User"));
    assert_eq!(user_type.kind, TypeKind::Structural); // interface → Structural
}

// ================================================================
// Type String Parser
// ================================================================

#[test]
fn test_type_string_simple() {
    let r = parse_type_string("string");
    assert_eq!(r.base, "string");
    assert!(r.params.is_empty());
    assert!(!r.is_union);
    assert!(!r.is_intersection);
}

#[test]
fn test_type_string_generic() {
    let r = parse_type_string("Promise<User>");
    assert_eq!(r.base, "Promise");
    assert_eq!(r.params, vec!["User"]);
}

#[test]
fn test_type_string_multiple_params() {
    let r = parse_type_string("Map<string, number>");
    assert_eq!(r.base, "Map");
    assert_eq!(r.params, vec!["string", "number"]);
}

#[test]
fn test_type_string_union() {
    let r = parse_type_string("string | number | null");
    assert!(r.is_union);
    assert_eq!(r.params, vec!["string", "number", "null"]);
}

#[test]
fn test_type_string_intersection() {
    let r = parse_type_string("User & Admin");
    assert!(r.is_intersection);
    assert_eq!(r.params, vec!["User", "Admin"]);
}

#[test]
fn test_type_string_nested_generics() {
    let r = parse_type_string("Promise<Result<User[], Error>>");
    assert_eq!(r.base, "Promise");
    assert_eq!(r.params, vec!["Result<User[], Error>"]);
}

// ================================================================
// Call Extraction
// ================================================================

#[test]
fn test_call_extraction() {
    use aivcs_core::parser::typescript::extract_calls;

    let calls = extract_calls("const x = foo(1); bar(2); if (true) { baz(); }");
    assert!(calls.contains(&"foo".to_string()));
    assert!(calls.contains(&"bar".to_string()));
    assert!(calls.contains(&"baz".to_string()));
    // Keywords should be excluded
    assert!(!calls.contains(&"if".to_string()));
}

// ================================================================
// Edge Cases
// ================================================================

#[test]
fn test_empty_source() {
    let result = parse("");
    assert!(result.entities.is_empty());
    assert!(result.imports.is_empty());
    assert!(result.exports.is_empty());
}

#[test]
fn test_export_wrapped_function() {
    let result = parse(
        r#"
export function publicApi(x: number): string {
  return x.toString();
}
"#,
    );

    // Entity should exist
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "test.module.publicApi");

    // Export should exist
    assert!(result.exports.iter().any(|e| e.name == "publicApi"));
}

#[test]
fn test_exported_arrow_function() {
    let result = parse(
        r#"
export const multiply = (a: number, b: number): number => a * b;
"#,
    );

    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "test.module.multiply");
    assert!(result.exports.iter().any(|e| e.name == "multiply"));
}

#[test]
fn test_multiple_entities_same_file() {
    let result = parse(
        r#"
interface Config {
  port: number;
  host: string;
}

function createServer(config: Config): void {}

const startServer = (port: number): Promise<void> => {};

class Server {
  listen() {}
  close() {}
}
"#,
    );

    let kinds: Vec<_> = result.entities.iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&EntityKind::Type));     // Config
    assert!(kinds.contains(&EntityKind::Function));  // createServer, startServer
    assert!(kinds.contains(&EntityKind::Class));     // Server
    assert!(kinds.contains(&EntityKind::Method));    // listen, close

    assert!(result.entities.len() >= 6); // Config + createServer + startServer + Server + listen + close
}
// ================================================================
// Implements & Extends Extraction
// ================================================================

#[test]
fn test_ts_extract_implements() {
    let source = r#"
interface Serializable {
    serialize(): string;
}

class User implements Serializable {
    serialize() { return "user"; }
}
"#;
    let parser = TypeScriptParser;
    let parse_result = parser.parse(source, Path::new("src/test.ts")).unwrap();
    let extraction = parser.extract_data_flow(&parse_result);

    // Find the Implements relationship
    let implements_rels: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Implements)
        .collect();

    assert_eq!(implements_rels.len(), 1);
    assert_eq!(implements_rels[0].from_id, "test.User");
    assert_eq!(implements_rels[0].to_id, "test.Serializable");
}

#[test]
fn test_ts_extract_multiple_implements() {
    let source = r#"
interface A { }
interface B { }

class Foo implements A, B {
}
"#;
    let parser = TypeScriptParser;
    let parse_result = parser.parse(source, Path::new("src/test.ts")).unwrap();
    let extraction = parser.extract_data_flow(&parse_result);

    let implements_rels: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Implements)
        .collect();

    assert_eq!(implements_rels.len(), 2);
    assert!(implements_rels.iter().any(|r| r.from_id == "test.Foo" && r.to_id == "test.A"));
    assert!(implements_rels.iter().any(|r| r.from_id == "test.Foo" && r.to_id == "test.B"));
}

#[test]
fn test_ts_extract_extends() {
    let source = r#"
class User {
    name: string;
}

class Admin extends User {
    role: string;
}
"#;
    let parser = TypeScriptParser;
    let parse_result = parser.parse(source, Path::new("src/test.ts")).unwrap();
    let extraction = parser.extract_data_flow(&parse_result);

    let extends_rels: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Extends)
        .collect();

    assert_eq!(extends_rels.len(), 1);
    assert_eq!(extends_rels[0].from_id, "test.Admin");
    assert_eq!(extends_rels[0].to_id, "test.User");
}

#[test]
fn test_extends_from_str_roundtrip() {
    assert_eq!(RelationshipType::Extends.as_str(), "extends");
    assert_eq!(RelationshipType::from_str("extends"), Some(RelationshipType::Extends));
}
