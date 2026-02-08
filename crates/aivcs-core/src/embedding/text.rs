use crate::model::{Adr, Entity};

/// Build the text used to generate an embedding for an entity.
///
/// Recipe from spec:
/// ```text
/// "{kind}: {name}\n{acceptance_criteria_joined}\n{source_truncated}"
/// ```
///
/// This captures both intent (via name + AC) and implementation (via source snippet).
/// The 200-char truncation prevents long function bodies from dominating the vector.
pub fn build_embedding_text(entity: &Entity, adr: Option<&Adr>) -> String {
    let mut parts = Vec::new();

    // Kind + Name
    parts.push(format!("{}: {}", entity.kind.as_str(), entity.name));

    // Acceptance criteria (if ADR exists)
    if let Some(adr) = adr {
        if !adr.acceptance_criteria.is_empty() {
            parts.push(adr.acceptance_criteria.join("\n"));
        }
    }

    // Source (truncated to 200 chars)
    if let Some(ref source) = entity.source {
        let truncated: String = source.chars().take(200).collect();
        parts.push(truncated);
    }

    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn make_entity(name: &str, kind: EntityKind, source: Option<&str>) -> Entity {
        Entity {
            id: "test_id".into(),
            name: name.into(),
            kind,
            parent_id: None,
            source: source.map(|s| s.to_string()),
            state: EntityState::Implemented,
            version_ns: None,
            file_path: None,
            intent: None,
            leading_comments: None,
            trailing_comments: None,
            created_at: 0,
            modified_at: 0,
        }
    }

    fn make_adr(criteria: Vec<&str>) -> Adr {
        Adr {
            id: "adr_id".into(),
            entity_id: "test_id".into(),
            chain_id: "ch_id".into(),
            acceptance_criteria: criteria.into_iter().map(|s| s.to_string()).collect(),
            adr_type: AdrType::Feature,
            context: None,
            alternatives: None,
            consequences: None,
            root_cause: None,
            created_at: 0,
        }
    }

    #[test]
    fn test_full_embedding_text() {
        let entity = make_entity(
            "auth.login",
            EntityKind::Function,
            Some("function login(email: string): User { return new User(); }"),
        );
        let adr = make_adr(vec![
            "login returns User on valid credentials",
            "login throws AuthError on bad credentials",
        ]);

        let text = build_embedding_text(&entity, Some(&adr));
        assert!(text.starts_with("function: auth.login\n"));
        assert!(text.contains("login returns User"));
        assert!(text.contains("login throws AuthError"));
        assert!(text.contains("function login(email: string)"));
    }

    #[test]
    fn test_no_adr() {
        let entity = make_entity(
            "utils.add",
            EntityKind::Function,
            Some("function add(a: number, b: number): number { return a + b; }"),
        );

        let text = build_embedding_text(&entity, None);
        assert_eq!(
            text,
            "function: utils.add\nfunction add(a: number, b: number): number { return a + b; }"
        );
    }

    #[test]
    fn test_no_source() {
        let entity = make_entity("auth.login", EntityKind::Function, None);
        let text = build_embedding_text(&entity, None);
        assert_eq!(text, "function: auth.login");
    }

    #[test]
    fn test_source_truncation() {
        let long_source = "x".repeat(500);
        let entity = make_entity("big.func", EntityKind::Function, Some(&long_source));

        let text = build_embedding_text(&entity, None);
        // kind + name + newline + 200 chars of source
        let expected_len = "function: big.func\n".len() + 200;
        assert_eq!(text.len(), expected_len);
    }
}
