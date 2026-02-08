use std::path::Path;

use aivcs_core::model::*;
use aivcs_core::parser::{LanguageParser, RustParser};

fn parse(source: &str) -> ParseResult {
    let parser = RustParser;
    parser.parse(source, Path::new("src/lib.rs")).unwrap()
}

fn parse_file(source: &str, path: &str) -> ParseResult {
    let parser = RustParser;
    parser.parse(source, Path::new(path)).unwrap()
}

// ================================================================
// Functions
// ================================================================

#[test]
fn test_parse_simple_function() {
    let result = parse("fn add(a: i32, b: i32) -> i32 {\n    a + b\n}");
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "lib.add");
    assert_eq!(result.entities[0].kind, EntityKind::Function);
    assert!(result.entities[0].source.contains("fn add"));
}

#[test]
fn test_parse_function_signature() {
    let result = parse("fn process(name: String, count: Option<u32>) -> Result<Vec<u8>, Error> {}");
    let entity = &result.entities[0];
    let sig = entity.signature.as_ref().unwrap();

    assert_eq!(sig.parameters.len(), 2);
    assert_eq!(sig.parameters[0].name, "name");
    assert_eq!(sig.parameters[0].type_name, "String");
    assert!(!sig.parameters[0].optional);

    assert_eq!(sig.parameters[1].name, "count");
    assert!(sig.parameters[1].type_name.contains("Option"));
    assert!(sig.parameters[1].optional);

    assert!(sig.return_type.is_some());
}

#[test]
fn test_parse_async_function() {
    let result = parse("async fn fetch_data() -> String {\n    \"hello\".to_string()\n}");
    let sig = result.entities[0].signature.as_ref().unwrap();
    assert!(sig.is_async);
}

#[test]
fn test_parse_pub_function() {
    let result = parse("pub fn public_fn() {}\nfn private_fn() {}");
    assert_eq!(result.entities.len(), 2);
}

// ================================================================
// Structs
// ================================================================

#[test]
fn test_parse_struct() {
    let result = parse("struct Point {\n    x: f64,\n    y: f64,\n}");
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "lib.Point");
    assert_eq!(result.entities[0].kind, EntityKind::Type);

    let td = result.entities[0].type_definition.as_ref().unwrap();
    assert_eq!(td.name, "Point");
    assert_eq!(td.kind, "struct");
}

#[test]
fn test_parse_tuple_struct() {
    let result = parse("struct Wrapper(i32);");
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "lib.Wrapper");
}

// ================================================================
// Enums
// ================================================================

#[test]
fn test_parse_enum() {
    let result = parse("enum Color {\n    Red,\n    Green,\n    Blue,\n}");
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "lib.Color");
    assert_eq!(result.entities[0].kind, EntityKind::Type);

    let td = result.entities[0].type_definition.as_ref().unwrap();
    assert_eq!(td.kind, "enum");
}

// ================================================================
// Traits
// ================================================================

#[test]
fn test_parse_trait() {
    let source = r#"trait Drawable {
    fn draw(&self);
    fn resize(&mut self, w: u32, h: u32);
}"#;
    let result = parse(source);

    // Should have: 2 methods + 1 trait
    let trait_entities: Vec<_> = result
        .entities
        .iter()
        .filter(|e| e.kind == EntityKind::Class)
        .collect();
    assert_eq!(trait_entities.len(), 1);
    assert_eq!(trait_entities[0].name, "lib.Drawable");
    assert_eq!(trait_entities[0].children.len(), 2);

    let methods: Vec<_> = result
        .entities
        .iter()
        .filter(|e| e.kind == EntityKind::Method)
        .collect();
    assert_eq!(methods.len(), 2);
    assert_eq!(methods[0].name, "lib.Drawable.draw");
    assert_eq!(methods[1].name, "lib.Drawable.resize");
}

// ================================================================
// Impl blocks
// ================================================================

#[test]
fn test_parse_impl() {
    let source = r#"impl Point {
    fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
    fn distance(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}"#;
    let result = parse(source);

    let methods: Vec<_> = result
        .entities
        .iter()
        .filter(|e| e.kind == EntityKind::Method)
        .collect();
    assert_eq!(methods.len(), 2);
    assert_eq!(methods[0].name, "lib.Point.new");
    assert_eq!(methods[1].name, "lib.Point.distance");
}

#[test]
fn test_parse_trait_impl() {
    let source = r#"impl Display for Point {
    fn fmt(&self, f: &mut Formatter) -> Result {
        write!(f, "({}, {})", self.x, self.y)
    }
}"#;
    let result = parse(source);

    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].kind, EntityKind::Method);
    // Trait impl methods get TypeName::TraitName.method naming
    assert!(result.entities[0].name.contains("Point"));
    assert!(result.entities[0].name.contains("Display"));
    assert!(result.entities[0].name.contains("fmt"));
}

// ================================================================
// Type aliases
// ================================================================

#[test]
fn test_parse_type_alias() {
    let result = parse("type Result<T> = std::result::Result<T, MyError>;");
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "lib.Result");
    assert_eq!(result.entities[0].kind, EntityKind::Type);
}

// ================================================================
// Macros
// ================================================================

#[test]
fn test_parse_macro_definition() {
    let source = r#"macro_rules! my_macro {
    ($x:expr) => {
        println!("{}", $x)
    };
}"#;
    let result = parse(source);
    assert_eq!(result.entities.len(), 1);
    assert_eq!(result.entities[0].name, "lib.my_macro");
    assert_eq!(result.entities[0].kind, EntityKind::Macro);
}

// ================================================================
// Use statements (imports)
// ================================================================

#[test]
fn test_parse_simple_use() {
    let result = parse("use std::collections::HashMap;");
    assert_eq!(result.imports.len(), 1);
    assert_eq!(result.imports[0].source, "std::collections");
    assert_eq!(result.imports[0].names, vec!["HashMap"]);
}

#[test]
fn test_parse_grouped_use() {
    let result = parse("use std::collections::{HashMap, HashSet};");
    assert_eq!(result.imports.len(), 1);
    assert_eq!(result.imports[0].source, "std::collections");
    assert!(result.imports[0].names.contains(&"HashMap".to_string()));
    assert!(result.imports[0].names.contains(&"HashSet".to_string()));
}

#[test]
fn test_parse_glob_use() {
    let result = parse("use std::collections::*;");
    assert_eq!(result.imports.len(), 1);
    assert!(result.imports[0].is_namespace);
}

// ================================================================
// Module naming
// ================================================================

#[test]
fn test_module_name_from_rust_path() {
    let result = parse_file("fn test() {}", "src/parser/rust.rs");
    assert_eq!(result.entities[0].name, "parser.rust.test");
}

#[test]
fn test_module_name_from_mod_rs() {
    let result = parse_file("fn test() {}", "src/parser/mod.rs");
    assert_eq!(result.entities[0].name, "parser.test");
}

// ================================================================
// Data flow extraction
// ================================================================

#[test]
fn test_data_flow_extraction() {
    let parser = RustParser;
    let source = r#"
struct User {
    name: String,
}

fn create_user(name: String) -> User {
    User { name }
}
"#;
    let result = parser.parse(source, Path::new("src/user.rs")).unwrap();
    let extraction = parser.extract_data_flow(&result);

    // Should have type nodes for: rs:User, String, User
    assert!(!extraction.types.is_empty());

    // Should have relationships: create_user CONSUMES String, PRODUCES User, User DEFINES rs:User
    let defines: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Defines)
        .collect();
    assert!(!defines.is_empty());

    let consumes: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Consumes)
        .collect();
    assert!(!consumes.is_empty());
}

#[test]
fn test_self_parameter_skipped_in_data_flow() {
    let parser = RustParser;
    let source = r#"
impl Foo {
    fn bar(&self, x: i32) -> String {
        format!("{}", x)
    }
}
"#;
    let result = parser.parse(source, Path::new("src/lib.rs")).unwrap();
    let extraction = parser.extract_data_flow(&result);

    // self parameter should be skipped — only x: i32 should generate a Consumes relationship
    let consumes: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Consumes)
        .collect();
    assert_eq!(consumes.len(), 1);
    assert!(consumes[0].metadata.as_ref().unwrap().to_string().contains("\"x\""));
}

// ================================================================
// Complex file
// ================================================================

#[test]
fn test_parse_complex_rust_file() {
    let source = r#"
use std::fmt;

/// A 2D point.
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub enum Shape {
    Circle(f64),
    Rectangle(f64, f64),
}

pub trait Drawable {
    fn draw(&self);
}

impl Drawable for Point {
    fn draw(&self) {
        println!("Drawing point at ({}, {})", self.x, self.y);
    }
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }

    pub fn distance(&self, other: &Point) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

pub fn origin() -> Point {
    Point::new(0.0, 0.0)
}
"#;
    let result = parse_file(source, "src/geometry.rs");

    // Entities: Point (struct), Shape (enum), Drawable (trait), draw (trait method),
    //           draw (impl method), new, distance, origin = 8 entities
    assert!(result.entities.len() >= 7);

    // Check we have the key entities
    let names: Vec<&str> = result.entities.iter().map(|e| e.name.as_str()).collect();
    assert!(names.iter().any(|n| n.contains("Point")));
    assert!(names.iter().any(|n| n.contains("Shape")));
    assert!(names.iter().any(|n| n.contains("Drawable")));
    assert!(names.iter().any(|n| n.contains("origin")));

    // Should have 1 import
    assert_eq!(result.imports.len(), 1);
}

// ================================================================
// Implements & Extends Extraction
// ================================================================

#[test]
fn test_rust_extract_implements() {
    let source = r#"
trait Display {
    fn fmt(&self) -> String;
}

struct User {
    name: String,
}

impl Display for User {
    fn fmt(&self) -> String {
        self.name.clone()
    }
}
"#;
    let parser = RustParser;
    let parse_result = parser.parse(source, Path::new("src/lib.rs")).unwrap();
    let extraction = parser.extract_data_flow(&parse_result);

    // Find the Implements relationship
    let implements_rels: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Implements)
        .collect();

    assert_eq!(implements_rels.len(), 1);
    assert_eq!(implements_rels[0].from_id, "lib.User");
    assert_eq!(implements_rels[0].to_id, "lib.Display");
}

#[test]
fn test_rust_extract_supertrait() {
    let source = r#"
trait Base {}
trait Other {}

trait Derived: Base + Other {
    fn method(&self);
}
"#;
    let parser = RustParser;
    let parse_result = parser.parse(source, Path::new("src/lib.rs")).unwrap();
    let extraction = parser.extract_data_flow(&parse_result);

    let extends_rels: Vec<_> = extraction
        .relationships
        .iter()
        .filter(|r| r.rel_type == RelationshipType::Extends)
        .collect();

    assert_eq!(extends_rels.len(), 2);
    assert!(extends_rels.iter().any(|r| r.from_id == "lib.Derived" && r.to_id == "lib.Base"));
    assert!(extends_rels.iter().any(|r| r.from_id == "lib.Derived" && r.to_id == "lib.Other"));
}
