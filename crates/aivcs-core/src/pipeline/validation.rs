use crate::error::{AivcsError, Result};

/// Input for test_proves validation.
#[derive(Debug, Clone)]
pub struct TestProvesInput {
    pub prove_text: String,
}

/// Validate test_proves against acceptance criteria.
///
/// Rules from the spec:
/// 1. Each prove string must be >= 20 characters
/// 2. Each prove must be a unique prefix of exactly one AC item
/// 3. All AC items must have at least one prove
pub fn validate_test_proves(
    acceptance_criteria: &[String],
    proves: &[String],
) -> Result<Vec<(i32, String)>> {
    let mut errors = Vec::new();

    if acceptance_criteria.is_empty() {
        return Err(AivcsError::ValidationFailed(
            "acceptance_criteria must not be empty".into(),
        ));
    }

    if proves.is_empty() {
        return Err(AivcsError::ValidationFailed(
            "test_proves must not be empty".into(),
        ));
    }

    // Rule 1: Each prove string >= 20 chars
    for (i, prove) in proves.iter().enumerate() {
        if prove.len() < 20 {
            errors.push(format!(
                "prove[{}] is {} chars (minimum 20): '{}'",
                i,
                prove.len(),
                prove
            ));
        }
    }

    if !errors.is_empty() {
        return Err(AivcsError::ValidationFailed(errors.join("; ")));
    }

    // Rule 2: Each prove is a unique prefix of exactly one AC
    // Build mapping: prove -> matching AC ordinals
    let mut prove_assignments: Vec<(i32, String)> = Vec::new();

    for prove in proves {
        let matching: Vec<usize> = acceptance_criteria
            .iter()
            .enumerate()
            .filter(|(_, ac)| ac.starts_with(prove.as_str()))
            .map(|(i, _)| i)
            .collect();

        if matching.is_empty() {
            errors.push(format!(
                "prove '{}' does not match any acceptance criterion",
                prove
            ));
        } else if matching.len() > 1 {
            errors.push(format!(
                "prove '{}' matches multiple criteria (indices {:?}) — must be unique prefix",
                prove, matching
            ));
        } else {
            prove_assignments.push((matching[0] as i32, prove.clone()));
        }
    }

    if !errors.is_empty() {
        return Err(AivcsError::ValidationFailed(errors.join("; ")));
    }

    // Rule 3: All AC items must have at least one prove
    let covered: std::collections::HashSet<i32> =
        prove_assignments.iter().map(|(idx, _)| *idx).collect();

    let uncovered: Vec<usize> = (0..acceptance_criteria.len())
        .filter(|i| !covered.contains(&(*i as i32)))
        .collect();

    if !uncovered.is_empty() {
        return Err(AivcsError::TestProvesCoverage { uncovered });
    }

    Ok(prove_assignments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_proves() {
        let ac = vec![
            "login function returns User on success".to_string(),
            "login function throws AuthError on bad credentials".to_string(),
        ];
        let proves = vec![
            "login function returns User".to_string(),
            "login function throws AuthError".to_string(),
        ];
        let result = validate_test_proves(&ac, &proves).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].0, 0);
        assert_eq!(result[1].0, 1);
    }

    #[test]
    fn test_prove_too_short() {
        let ac = vec!["login function works correctly".to_string()];
        let proves = vec!["short".to_string()];
        let err = validate_test_proves(&ac, &proves).unwrap_err();
        match err {
            AivcsError::ValidationFailed(msg) => {
                assert!(msg.contains("minimum 20"));
            }
            _ => panic!("expected ValidationFailed"),
        }
    }

    #[test]
    fn test_prove_no_match() {
        let ac = vec!["login function returns User on success".to_string()];
        let proves = vec!["something totally different here".to_string()];
        let err = validate_test_proves(&ac, &proves).unwrap_err();
        match err {
            AivcsError::ValidationFailed(msg) => {
                assert!(msg.contains("does not match"));
            }
            _ => panic!("expected ValidationFailed"),
        }
    }

    #[test]
    fn test_prove_ambiguous_prefix() {
        let ac = vec![
            "login returns User for valid email".to_string(),
            "login returns User for valid token".to_string(),
        ];
        let proves = vec!["login returns User for valid".to_string()];
        let err = validate_test_proves(&ac, &proves).unwrap_err();
        match err {
            AivcsError::ValidationFailed(msg) => {
                assert!(msg.contains("multiple criteria"));
            }
            _ => panic!("expected ValidationFailed"),
        }
    }

    #[test]
    fn test_uncovered_ac() {
        let ac = vec![
            "login function returns User on success".to_string(),
            "login function throws AuthError on bad credentials".to_string(),
        ];
        let proves = vec!["login function returns User".to_string()];
        let err = validate_test_proves(&ac, &proves).unwrap_err();
        match err {
            AivcsError::TestProvesCoverage { uncovered } => {
                assert_eq!(uncovered, vec![1]);
            }
            _ => panic!("expected TestProvesCoverage"),
        }
    }

    #[test]
    fn test_empty_ac() {
        let ac: Vec<String> = vec![];
        let proves = vec!["some prove text that is long enough".to_string()];
        let err = validate_test_proves(&ac, &proves).unwrap_err();
        match err {
            AivcsError::ValidationFailed(msg) => {
                assert!(msg.contains("acceptance_criteria must not be empty"));
            }
            _ => panic!("expected ValidationFailed"),
        }
    }

    #[test]
    fn test_empty_proves() {
        let ac = vec!["login function returns User on success".to_string()];
        let proves: Vec<String> = vec![];
        let err = validate_test_proves(&ac, &proves).unwrap_err();
        match err {
            AivcsError::ValidationFailed(msg) => {
                assert!(msg.contains("test_proves must not be empty"));
            }
            _ => panic!("expected ValidationFailed"),
        }
    }
}
