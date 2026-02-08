use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

fn aivcs_bin() -> String {
    // Use the debug binary from cargo build
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    format!("{}/../../target/debug/aivcs", manifest_dir)
}

fn run_aivcs(args: &[&str], cwd: &Path) -> (String, String, bool) {
    let output = Command::new(aivcs_bin())
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("failed to run aivcs");

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    (stdout, stderr, output.status.success())
}

fn run_aivcs_json(args: &[&str], cwd: &Path) -> serde_json::Value {
    let mut json_args = vec!["--json"];
    json_args.extend_from_slice(args);

    let (stdout, stderr, success) = run_aivcs(&json_args, cwd);

    if !success {
        panic!("aivcs command failed:\nstdout: {}\nstderr: {}", stdout, stderr);
    }

    match serde_json::from_str(&stdout) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Failed to parse JSON output:\n{}", stdout);
            eprintln!("Parse error: {}", e);
            panic!("JSON parse failed");
        }
    }
}

// ================================================================
// Test: Full TypeScript Workflow
// ================================================================

#[test]
fn test_typescript_full_workflow() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // 1. Initialize
    let result = run_aivcs_json(&["init", "--name", "test-project"], root);
    assert_eq!(result["status"], "initialized");

    // 2. Create a TypeScript file
    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(
        src_dir.join("math.ts"),
        r#"export function add(a: number, b: number): number {
  return a + b;
}

export function multiply(x: number, y: number): number {
  return x * y;
}
"#,
    )
    .unwrap();

    // 3. Ingest (without --force, entities start as DEFINED)
    let result = run_aivcs_json(&["ingest", "src/math.ts"], root);
    assert_eq!(result["status"], "ingested");
    assert_eq!(result["new_entities"].as_array().unwrap().len(), 2);

    // 4. List entities (2 functions + 1 module)
    let result = run_aivcs_json(&["list"], root);
    let entities = result["entities"].as_array().unwrap();
    assert_eq!(entities.len(), 3);

    // 5. Get specific entity
    let result = run_aivcs_json(&["get", "math.add"], root);
    assert_eq!(result["name"], "math.add");
    assert_eq!(result["state"], "DEFINED");

    // 6. Re-ingest with --force to promote to IMPLEMENTED
    let result = run_aivcs_json(&["ingest", "src/math.ts", "--force"], root);
    assert_eq!(result["updated_entities"].as_array().unwrap().len(), 2);

    // 7. Verify state changed
    let result = run_aivcs_json(&["get", "math.add"], root);
    assert_eq!(result["state"], "IMPLEMENTED");

    // 8. Check history
    let result = run_aivcs_json(&["history", "math.add"], root);
    let changes = result["changes"].as_array().unwrap();
    assert!(!changes.is_empty());

    // 9. Modify file externally
    fs::write(
        src_dir.join("math.ts"),
        r#"export function add(a: number, b: number): number {
  // Updated implementation
  return a + b;
}

export function multiply(x: number, y: number): number {
  return x * y;
}
"#,
    )
    .unwrap();

    // 10. Detect drift (file was modified after ingest, so drift is detected)
    let result = run_aivcs_json(&["drift"], root);
    let drifted_count = result["drifted_count"].as_u64().unwrap();
    assert_eq!(drifted_count, 1); // Drift detected - file modified after ingest

    // 11. Ingest to resolve drift (only add function changed, multiply unchanged)
    let result = run_aivcs_json(&["ingest", "src/math.ts", "--force"], root);
    assert_eq!(result["updated_entities"].as_array().unwrap().len(), 1);

    // 12. Drift resolved
    let result = run_aivcs_json(&["drift"], root);
    let drifted_count = result["drifted_count"].as_u64().unwrap();
    assert_eq!(drifted_count, 0);

    // 13. Render file
    let result = run_aivcs_json(&["render", "src/math.ts"], root);
    assert!(result["content"].as_str().unwrap().contains("function add"));

    // 14. Materialize (overwrite disk with graph content)
    let result = run_aivcs_json(&["render", "src/math.ts", "--materialize"], root);
    assert_eq!(result["state"], "materialized");

    // 15. Modify file again
    fs::write(
        src_dir.join("math.ts"),
        r#"export function add(a: number, b: number): number {
  // Final modification
  return a + b;
}

export function multiply(x: number, y: number): number {
  return x * y;
}
"#,
    )
    .unwrap();

    // 16. Drift detected again
    let result = run_aivcs_json(&["drift"], root);
    let drifted_count = result["drifted_count"].as_u64().unwrap();
    assert_eq!(drifted_count, 1);
}

// ================================================================
// Test: Rust Workflow
// ================================================================

#[test]
fn test_rust_workflow() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(
        src_dir.join("geometry.rs"),
        r#"pub struct Point {
    pub x: f64,
    pub y: f64,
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
"#,
    )
    .unwrap();

    // Ingest Rust file
    let result = run_aivcs_json(&["ingest", "src/geometry.rs", "--lang", "rust", "--force"], root);
    assert_eq!(result["status"], "ingested");
    let new_entities = result["new_entities"].as_array().unwrap();
    // Point struct + 2 impl methods + origin function = 4
    assert!(new_entities.len() >= 3);

    // List types
    let result = run_aivcs_json(&["list", "--kind", "type"], root);
    let entities = result["entities"].as_array().unwrap();
    assert_eq!(entities.len(), 1); // Point struct

    // Get struct
    let result = run_aivcs_json(&["get", "geometry.Point"], root);
    assert_eq!(result["name"], "geometry.Point");
    assert_eq!(result["kind"], "type");
}

// ================================================================
// Test: Status Command
// ================================================================

#[test]
fn test_status_command() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    // Empty project
    let result = run_aivcs_json(&["status"], root);
    assert_eq!(result["entities"]["total"], 0);
    assert_eq!(result["chains"]["total"], 0);

    // Add some entities
    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("test.ts"), "export function test() {}").unwrap();

    run_aivcs_json(&["ingest", "src/test.ts", "--force"], root);

    let result = run_aivcs_json(&["status"], root);
    assert!(result["entities"]["total"].as_u64().unwrap() > 0);
}

// ================================================================
// Test: Error Cases
// ================================================================

#[test]
fn test_get_nonexistent_entity() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let result = run_aivcs_json(&["get", "nonexistent.entity"], root);
    assert!(result["error"].is_string());
}

#[test]
fn test_ingest_nonexistent_file() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let (stdout, stderr, success) = run_aivcs(&["--json", "ingest", "nonexistent.ts"], root);
    assert!(!success);
    assert!(stderr.contains("not found") || stdout.contains("not found"));
}

#[test]
fn test_ingest_unsupported_language() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("test.py"), "def test(): pass").unwrap();

    let (stdout, stderr, success) = run_aivcs(&["--json", "ingest", "src/test.py", "--lang", "python"], root);
    assert!(!success);
    assert!(stderr.contains("unsupported") || stdout.contains("unsupported"));
}

// ================================================================
// Test: Multi-file Project
// ================================================================

#[test]
fn test_multi_file_project() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();

    // Create multiple files
    fs::write(
        src_dir.join("user.ts"),
        r#"export interface User {
  id: string;
  name: string;
}

export function createUser(name: string): User {
  return { id: "123", name };
}
"#,
    )
    .unwrap();

    fs::write(
        src_dir.join("auth.ts"),
        r#"export function login(username: string, password: string): boolean {
  return true;
}

export function logout(): void {
  // logout logic
}
"#,
    )
    .unwrap();

    // Ingest both
    run_aivcs_json(&["ingest", "src/user.ts", "--force"], root);
    run_aivcs_json(&["ingest", "src/auth.ts", "--force"], root);

    // Check total count
    let result = run_aivcs_json(&["list"], root);
    let entities = result["entities"].as_array().unwrap();
    assert!(entities.len() >= 4); // User interface, createUser, login, logout

    // Filter by kind
    let result = run_aivcs_json(&["list", "--kind", "function"], root);
    let entities = result["entities"].as_array().unwrap();
    assert_eq!(entities.len(), 3); // createUser, login, logout

    let result = run_aivcs_json(&["list", "--kind", "type"], root);
    let entities = result["entities"].as_array().unwrap();
    assert_eq!(entities.len(), 1); // User interface
}

// ================================================================
// Test: History Tracking
// ================================================================

#[test]
fn test_history_tracking() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();

    // Version 1
    fs::write(
        src_dir.join("counter.ts"),
        "export function increment(n: number): number { return n + 1; }",
    )
    .unwrap();
    run_aivcs_json(&["ingest", "src/counter.ts", "--force"], root);

    // Version 2 - modify source
    fs::write(
        src_dir.join("counter.ts"),
        "export function increment(n: number): number { return n + 2; }",
    )
    .unwrap();
    run_aivcs_json(&["ingest", "src/counter.ts", "--force"], root);

    // Check history shows changes
    let result = run_aivcs_json(&["history", "counter.increment"], root);
    let changes = result["changes"].as_array().unwrap();
    assert!(changes.len() >= 1);
}

// ================================================================
// Test: CLI Non-JSON Output
// ================================================================

#[test]
fn test_human_readable_output() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let (stdout, _stderr, success) = run_aivcs(&["init"], root);
    assert!(success);
    assert!(stdout.contains("Initialized") || stdout.contains("initialized"));

    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("test.ts"), "export function test() {}").unwrap();

    let (stdout, _stderr, success) = run_aivcs(&["ingest", "src/test.ts"], root);
    assert!(success);
    assert!(stdout.contains("Ingested") || stdout.contains("New entities"));

    let (stdout, _stderr, success) = run_aivcs(&["list"], root);
    assert!(success);
    assert!(stdout.contains("test.test") || stdout.contains("function"));
}

// ================================================================
// Test: Render and Materialize
// ================================================================

#[test]
fn test_render_and_materialize() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    run_aivcs_json(&["init"], root);

    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(
        src_dir.join("calc.ts"),
        "export function calculate(x: number): number { return x * 2; }",
    )
    .unwrap();

    run_aivcs_json(&["ingest", "src/calc.ts", "--force"], root);

    // Render without materializing
    let result = run_aivcs_json(&["render", "src/calc.ts"], root);
    let content = result["content"].as_str().unwrap();
    assert!(content.contains("calculate"));
    assert!(!src_dir.join("calc.ts").exists() || fs::read_to_string(src_dir.join("calc.ts")).unwrap().contains("calculate"));

    // Render with materialize
    fs::remove_file(src_dir.join("calc.ts")).ok();
    assert!(!src_dir.join("calc.ts").exists());

    run_aivcs_json(&["render", "src/calc.ts", "--materialize"], root);
    assert!(src_dir.join("calc.ts").exists());
    let content = fs::read_to_string(src_dir.join("calc.ts")).unwrap();
    assert!(content.contains("calculate"));
}
