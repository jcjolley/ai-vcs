/// Result of parsing a type string like "Promise<User>" or "string | number".
#[derive(Debug, Clone, PartialEq)]
pub struct TypeStringInfo {
    /// The base type name (e.g., "Promise", "string | number").
    pub base: String,
    /// Type parameters or union/intersection members.
    pub params: Vec<String>,
    pub is_union: bool,
    pub is_intersection: bool,
}

/// Parse a type string and extract its components.
///
/// Examples:
/// - `"string"` → base="string", params=[], union=false, intersection=false
/// - `"Promise<User>"` → base="Promise", params=["User"]
/// - `"Map<string, number>"` → base="Map", params=["string", "number"]
/// - `"string | number"` → base="string | number", params=["string", "number"], union=true
/// - `"User & Admin"` → base="User & Admin", params=["User", "Admin"], intersection=true
pub fn parse_type_string(type_str: &str) -> TypeStringInfo {
    let trimmed = type_str.trim();

    // Check for union types
    if trimmed.contains(" | ") {
        let members: Vec<String> = trimmed.split(" | ").map(|t| t.trim().to_string()).collect();
        return TypeStringInfo {
            base: trimmed.to_string(),
            params: members,
            is_union: true,
            is_intersection: false,
        };
    }

    // Check for intersection types
    if trimmed.contains(" & ") {
        let members: Vec<String> = trimmed.split(" & ").map(|t| t.trim().to_string()).collect();
        return TypeStringInfo {
            base: trimmed.to_string(),
            params: members,
            is_union: false,
            is_intersection: true,
        };
    }

    // Check for generic types: Name<Param1, Param2>
    if let Some(angle_pos) = trimmed.find('<') {
        if trimmed.ends_with('>') {
            let base = trimmed[..angle_pos].to_string();
            let inner = &trimmed[angle_pos + 1..trimmed.len() - 1];

            // Split params respecting nesting depth
            let params = split_type_params(inner);

            return TypeStringInfo {
                base,
                params,
                is_union: false,
                is_intersection: false,
            };
        }
    }

    // Simple type
    TypeStringInfo {
        base: trimmed.to_string(),
        params: Vec::new(),
        is_union: false,
        is_intersection: false,
    }
}

/// Split comma-separated type parameters, respecting nested angle brackets.
/// e.g., "string, Array<User>" → ["string", "Array<User>"]
fn split_type_params(s: &str) -> Vec<String> {
    let mut params = Vec::new();
    let mut depth = 0;
    let mut start = 0;

    for (i, c) in s.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            ',' if depth == 0 => {
                params.push(s[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }

    let last = s[start..].trim();
    if !last.is_empty() {
        params.push(last.to_string());
    }

    params
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_type() {
        let r = parse_type_string("string");
        assert_eq!(r.base, "string");
        assert!(r.params.is_empty());
        assert!(!r.is_union);
        assert!(!r.is_intersection);
    }

    #[test]
    fn test_generic_type() {
        let r = parse_type_string("Promise<User>");
        assert_eq!(r.base, "Promise");
        assert_eq!(r.params, vec!["User"]);
    }

    #[test]
    fn test_multiple_type_params() {
        let r = parse_type_string("Map<string, number>");
        assert_eq!(r.base, "Map");
        assert_eq!(r.params, vec!["string", "number"]);
    }

    #[test]
    fn test_nested_generics() {
        let r = parse_type_string("Promise<Result<User[], Error>>");
        assert_eq!(r.base, "Promise");
        assert_eq!(r.params, vec!["Result<User[], Error>"]);
    }

    #[test]
    fn test_union_type() {
        let r = parse_type_string("string | number | null");
        assert!(r.is_union);
        assert_eq!(r.params, vec!["string", "number", "null"]);
    }

    #[test]
    fn test_intersection_type() {
        let r = parse_type_string("User & Admin");
        assert!(r.is_intersection);
        assert_eq!(r.params, vec!["User", "Admin"]);
    }
}
