use crate::error::Result;
use crate::model::Entity;

use super::{ImportStatement, LanguageRenderer};

/// TypeScript file renderer.
///
/// Produces `.ts` file content from entities and their metadata.
/// Output structure: preamble → imports → entities (with comments).
pub struct TypeScriptRenderer;

impl LanguageRenderer for TypeScriptRenderer {
    fn render(
        &self,
        preamble: Option<&str>,
        entities: &[&Entity],
        imports: &[ImportStatement],
    ) -> Result<String> {
        let mut parts: Vec<String> = Vec::new();

        // 1. Preamble (shebangs, license headers, directives)
        if let Some(preamble) = preamble {
            let trimmed = preamble.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
                parts.push(String::new()); // blank line after preamble
            }
        }

        // 2. Import statements
        if !imports.is_empty() {
            let mut import_lines: Vec<String> = Vec::new();
            for import in imports {
                if import.is_default && import.names.len() == 1 {
                    import_lines.push(format!(
                        "import {} from '{}';",
                        import.names[0], import.source
                    ));
                } else if import.names.is_empty() {
                    import_lines.push(format!("import '{}';", import.source));
                } else {
                    import_lines.push(format!(
                        "import {{ {} }} from '{}';",
                        import.names.join(", "),
                        import.source
                    ));
                }
            }
            parts.push(import_lines.join("\n"));
            parts.push(String::new()); // blank line after imports
        }

        // 3. Entities (with leading/trailing comments)
        for (i, entity) in entities.iter().enumerate() {
            let mut entity_parts: Vec<String> = Vec::new();

            // Leading comments
            if let Some(ref leading) = entity.leading_comments {
                let trimmed = leading.trim();
                if !trimmed.is_empty() {
                    entity_parts.push(trimmed.to_string());
                }
            }

            // Source
            if let Some(ref source) = entity.source {
                entity_parts.push(source.clone());
            }

            // Trailing comments
            if let Some(ref trailing) = entity.trailing_comments {
                let trimmed = trailing.trim();
                if !trimmed.is_empty() {
                    entity_parts.push(trimmed.to_string());
                }
            }

            parts.push(entity_parts.join("\n"));

            // Blank line between entities (not after last)
            if i < entities.len() - 1 {
                parts.push(String::new());
            }
        }

        let content = parts.join("\n");
        // Ensure file ends with newline
        Ok(if content.ends_with('\n') {
            content
        } else {
            content + "\n"
        })
    }

    fn extension(&self) -> &str {
        "ts"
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
            file_path: Some("src/test.ts".into()),
            intent: None,
            leading_comments: leading.map(|s| s.to_string()),
            trailing_comments: trailing.map(|s| s.to_string()),
            created_at: 0,
            modified_at: 0,
        }
    }

    #[test]
    fn test_render_basic() {
        let renderer = TypeScriptRenderer;
        let e1 = make_entity("add", "function add(a: number, b: number): number {\n  return a + b;\n}", None, None);
        let entities: Vec<&Entity> = vec![&e1];

        let content = renderer.render(None, &entities, &[]).unwrap();
        assert!(content.contains("function add(a: number, b: number)"));
        assert!(content.ends_with('\n'));
    }

    #[test]
    fn test_render_with_preamble() {
        let renderer = TypeScriptRenderer;
        let e1 = make_entity("greet", "function greet(): string {\n  return 'hello';\n}", None, None);
        let entities: Vec<&Entity> = vec![&e1];

        let content = renderer
            .render(Some("// @ts-nocheck\n// License: MIT"), &entities, &[])
            .unwrap();

        assert!(content.starts_with("// @ts-nocheck\n// License: MIT\n"));
    }

    #[test]
    fn test_render_with_imports() {
        let renderer = TypeScriptRenderer;
        let e1 = make_entity("login", "function login(): User {\n  return new User();\n}", None, None);
        let entities: Vec<&Entity> = vec![&e1];

        let imports = vec![
            ImportStatement {
                source: "./models".into(),
                names: vec!["User".into(), "AuthError".into()],
                is_default: false,
            },
            ImportStatement {
                source: "express".into(),
                names: vec!["Router".into()],
                is_default: true,
            },
        ];

        let content = renderer.render(None, &entities, &imports).unwrap();
        assert!(content.contains("import { User, AuthError } from './models';"));
        assert!(content.contains("import Router from 'express';"));
    }

    #[test]
    fn test_render_with_comments() {
        let renderer = TypeScriptRenderer;
        let e1 = make_entity(
            "add",
            "function add(a: number, b: number): number {\n  return a + b;\n}",
            Some("/** Adds two numbers */"),
            None,
        );
        let e2 = make_entity(
            "sub",
            "function sub(a: number, b: number): number {\n  return a - b;\n}",
            Some("/** Subtracts two numbers */"),
            Some("// end of math functions"),
        );
        let entities: Vec<&Entity> = vec![&e1, &e2];

        let content = renderer.render(None, &entities, &[]).unwrap();
        assert!(content.contains("/** Adds two numbers */\nfunction add"));
        assert!(content.contains("/** Subtracts two numbers */\nfunction sub"));
        assert!(content.contains("// end of math functions"));
    }

    #[test]
    fn test_render_multiple_entities_separated() {
        let renderer = TypeScriptRenderer;
        let e1 = make_entity("a", "function a() {}", None, None);
        let e2 = make_entity("b", "function b() {}", None, None);
        let entities: Vec<&Entity> = vec![&e1, &e2];

        let content = renderer.render(None, &entities, &[]).unwrap();
        assert!(content.contains("function a() {}\n\nfunction b() {}"));
    }

    #[test]
    fn test_render_empty_entities() {
        let renderer = TypeScriptRenderer;
        let entities: Vec<&Entity> = vec![];
        let content = renderer.render(Some("// header"), &entities, &[]).unwrap();
        assert!(content.contains("// header"));
    }
}
