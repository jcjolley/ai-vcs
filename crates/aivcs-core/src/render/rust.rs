use crate::error::Result;
use crate::model::Entity;

use super::{ImportStatement, LanguageRenderer};

/// Rust file renderer.
///
/// Produces `.rs` file content from entities and their metadata.
/// Output structure: preamble → use statements → entities (with comments).
pub struct RustRenderer;

impl LanguageRenderer for RustRenderer {
    fn render(
        &self,
        preamble: Option<&str>,
        entities: &[&Entity],
        imports: &[ImportStatement],
    ) -> Result<String> {
        let mut parts: Vec<String> = Vec::new();

        // 1. Preamble (module-level attributes, license headers)
        if let Some(preamble) = preamble {
            let trimmed = preamble.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
                parts.push(String::new());
            }
        }

        // 2. Use statements
        if !imports.is_empty() {
            let mut use_lines: Vec<String> = Vec::new();
            for import in imports {
                if import.names.len() == 1 && import.names[0] != "*" {
                    use_lines.push(format!(
                        "use {}::{};",
                        import.source, import.names[0]
                    ));
                } else if import.names.len() == 1 && import.names[0] == "*" {
                    use_lines.push(format!("use {}::*;", import.source));
                } else if import.names.is_empty() {
                    use_lines.push(format!("use {};", import.source));
                } else {
                    use_lines.push(format!(
                        "use {}::{{{}}};",
                        import.source,
                        import.names.join(", ")
                    ));
                }
            }
            parts.push(use_lines.join("\n"));
            parts.push(String::new());
        }

        // 3. Entities (with leading/trailing comments)
        for (i, entity) in entities.iter().enumerate() {
            let mut entity_parts: Vec<String> = Vec::new();

            if let Some(ref leading) = entity.leading_comments {
                let trimmed = leading.trim();
                if !trimmed.is_empty() {
                    entity_parts.push(trimmed.to_string());
                }
            }

            if let Some(ref source) = entity.source {
                entity_parts.push(source.clone());
            }

            if let Some(ref trailing) = entity.trailing_comments {
                let trimmed = trailing.trim();
                if !trimmed.is_empty() {
                    entity_parts.push(trimmed.to_string());
                }
            }

            parts.push(entity_parts.join("\n"));

            if i < entities.len() - 1 {
                parts.push(String::new());
            }
        }

        let content = parts.join("\n");
        Ok(if content.ends_with('\n') {
            content
        } else {
            content + "\n"
        })
    }

    fn extension(&self) -> &str {
        "rs"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn make_entity(
        name: &str,
        source: &str,
        leading: Option<&str>,
        trailing: Option<&str>,
    ) -> Entity {
        Entity {
            id: format!("ent_{}", name),
            name: name.into(),
            kind: EntityKind::Function,
            parent_id: None,
            source: Some(source.into()),
            state: EntityState::Implemented,
            version_ns: None,
            file_path: Some("src/lib.rs".into()),
            intent: None,
            leading_comments: leading.map(|s| s.to_string()),
            trailing_comments: trailing.map(|s| s.to_string()),
            created_at: 0,
            modified_at: 0,
        }
    }

    #[test]
    fn test_render_basic() {
        let renderer = RustRenderer;
        let e1 = make_entity("add", "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}", None, None);
        let entities: Vec<&Entity> = vec![&e1];

        let content = renderer.render(None, &entities, &[]).unwrap();
        assert!(content.contains("fn add(a: i32, b: i32)"));
        assert!(content.ends_with('\n'));
    }

    #[test]
    fn test_render_with_preamble() {
        let renderer = RustRenderer;
        let e1 = make_entity("greet", "fn greet() -> &'static str {\n    \"hello\"\n}", None, None);
        let entities: Vec<&Entity> = vec![&e1];

        let content = renderer
            .render(Some("#![allow(unused)]\n// License: MIT"), &entities, &[])
            .unwrap();

        assert!(content.starts_with("#![allow(unused)]\n// License: MIT\n"));
    }

    #[test]
    fn test_render_with_use_statements() {
        let renderer = RustRenderer;
        let e1 = make_entity("run", "fn run() {}", None, None);
        let entities: Vec<&Entity> = vec![&e1];

        let imports = vec![
            ImportStatement {
                source: "std::collections".into(),
                names: vec!["HashMap".into(), "HashSet".into()],
                is_default: false,
            },
            ImportStatement {
                source: "serde".into(),
                names: vec!["Serialize".into()],
                is_default: false,
            },
        ];

        let content = renderer.render(None, &entities, &imports).unwrap();
        assert!(content.contains("use std::collections::{HashMap, HashSet};"));
        assert!(content.contains("use serde::Serialize;"));
    }

    #[test]
    fn test_render_with_comments() {
        let renderer = RustRenderer;
        let e1 = make_entity(
            "add",
            "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}",
            Some("/// Adds two numbers"),
            None,
        );
        let e2 = make_entity(
            "sub",
            "fn sub(a: i32, b: i32) -> i32 {\n    a - b\n}",
            Some("/// Subtracts two numbers"),
            Some("// end of math functions"),
        );
        let entities: Vec<&Entity> = vec![&e1, &e2];

        let content = renderer.render(None, &entities, &[]).unwrap();
        assert!(content.contains("/// Adds two numbers\nfn add"));
        assert!(content.contains("/// Subtracts two numbers\nfn sub"));
        assert!(content.contains("// end of math functions"));
    }

    #[test]
    fn test_render_multiple_entities_separated() {
        let renderer = RustRenderer;
        let e1 = make_entity("a", "fn a() {}", None, None);
        let e2 = make_entity("b", "fn b() {}", None, None);
        let entities: Vec<&Entity> = vec![&e1, &e2];

        let content = renderer.render(None, &entities, &[]).unwrap();
        assert!(content.contains("fn a() {}\n\nfn b() {}"));
    }
}
