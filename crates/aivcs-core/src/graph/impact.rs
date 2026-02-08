use std::path::Path;

use crate::error::Result;
use crate::model::*;
use crate::parser::LanguageParser;
use crate::storage::Storage;

use super::traversal::{GraphTraversal, TraversalDirection};

// ================================================================
// Output types
// ================================================================

#[derive(Debug, Clone, serde::Serialize)]
pub struct WhatIfResult {
    pub summary: String,
    pub contract_changes: Vec<ContractChange>,
    pub affected_entities: Vec<AffectedEntity>,
    pub test_implications: Vec<TestImplication>,
    pub breaking_changes: Vec<BreakingChange>,
    pub suggestions: Vec<String>,
    pub metrics: WhatIfMetrics,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ContractChange {
    #[serde(rename = "type")]
    pub change_type: String, // consumes_added, consumes_removed, produces_changed, etc.
    pub breaking: bool,
    pub details: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AffectedEntity {
    pub id: String,
    pub name: String,
    pub depth: u32,
    pub reason: String,
    pub change_required: bool,
    pub auto_fixable: bool,
    pub suggested_fix: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TestImplication {
    pub id: String,
    pub name: String,
    pub still_valid: bool,
    pub reason: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BreakingChange {
    pub severity: String, // "high", "medium", "low"
    pub description: String,
    pub affected_count: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WhatIfMetrics {
    pub affected_count: usize,
    pub breaking_count: usize,
    pub test_count: usize,
    pub tests_invalid: usize,
    pub risk_score: f32,
    pub risk: String, // "high", "medium", "low"
}

// ================================================================
// Analysis engine
// ================================================================

pub struct WhatIfAnalysis<'a> {
    storage: &'a dyn Storage,
    graph: GraphTraversal<'a>,
}

impl<'a> WhatIfAnalysis<'a> {
    pub fn new(storage: &'a dyn Storage) -> Self {
        let graph = GraphTraversal::new(storage);
        Self { storage, graph }
    }

    /// Run a whatIf analysis: given an entity and proposed new source,
    /// determine what breaks.
    pub async fn analyze(
        &self,
        entity_id: &str,
        proposed_source: &str,
        parser: &dyn LanguageParser,
        include_transitive: bool,
        max_depth: u32,
    ) -> Result<WhatIfResult> {
        let entity = self
            .storage
            .get_entity(entity_id).await?
            .ok_or_else(|| crate::error::AivcsError::EntityNotFound(entity_id.to_string()))?;

        // Get current contract (consumes/produces/throws)
        let (old_consumes, old_produces, old_throws) =
            self.graph.entity_data_flow(entity_id).await?;

        // Parse proposed source to get new contract
        let file_path = entity
            .file_path
            .as_deref()
            .unwrap_or("src/unknown.ts");
        let parse_result = parser.parse(proposed_source, Path::new(file_path))?;

        // Extract signature from the first matching entity in parse result
        let new_sig = parse_result
            .entities
            .first()
            .and_then(|e| e.signature.clone());

        // Detect contract changes
        let mut contract_changes = Vec::new();
        let mut breaking_changes = Vec::new();

        if let Some(ref sig) = new_sig {
            // Compare parameters (consumes)
            detect_param_changes(&old_consumes, &sig.parameters, &mut contract_changes);

            // Compare return type (produces)
            detect_return_changes(&old_produces, &sig.return_type, &mut contract_changes);

            // Compare throws
            detect_throws_changes(&old_throws, &sig.throws, &mut contract_changes);
        }

        // Classify breaking changes
        for change in &contract_changes {
            if change.breaking {
                let severity = if change.change_type.contains("removed")
                    || change.change_type == "produces_changed"
                {
                    "high"
                } else {
                    "medium"
                };
                breaking_changes.push(BreakingChange {
                    severity: severity.to_string(),
                    description: change.details.clone(),
                    affected_count: 0, // updated below
                });
            }
        }

        // Find affected entities via graph traversal
        let depth = if include_transitive { max_depth } else { 1 };
        let traversal_results = self.graph.traverse(
            entity_id,
            TraversalDirection::Incoming,
            depth,
            Some(&[
                RelationshipType::Calls,
                RelationshipType::Consumes,
                RelationshipType::Imports,
            ]),
        ).await?;

        let affected_entities: Vec<AffectedEntity> = traversal_results
            .iter()
            .map(|r| {
                let change_required = !contract_changes.is_empty()
                    && contract_changes.iter().any(|c| c.breaking);
                AffectedEntity {
                    id: r.entity_id.clone(),
                    name: r.entity_name.clone(),
                    depth: r.depth,
                    reason: format!(
                        "Reaches changed entity via {:?} at depth {}",
                        r.relationship_type, r.depth
                    ),
                    change_required,
                    auto_fixable: false,
                    suggested_fix: None,
                }
            })
            .collect();

        // Update breaking change affected counts
        for bc in &mut breaking_changes {
            bc.affected_count = affected_entities.len();
        }

        // Find test implications
        let test_rels = self.storage.get_relationships_to(entity_id).await?;

        // Collect test entity IDs first
        let test_from_ids: Vec<&str> = test_rels
            .iter()
            .filter(|r| r.rel_type == RelationshipType::TestedBy)
            .map(|r| r.from_id.as_str())
            .collect();

        // Then fetch entities and build implications
        let mut test_implications: Vec<TestImplication> = Vec::new();
        for from_id in test_from_ids {
            if let Some(e) = self.storage.get_entity(from_id).await? {
                let still_valid = contract_changes.is_empty()
                    || !contract_changes.iter().any(|c| c.breaking);
                test_implications.push(TestImplication {
                    id: e.id,
                    name: e.name,
                    still_valid,
                    reason: if still_valid {
                        "No breaking contract changes".into()
                    } else {
                        "Contract changed — test may need updating".into()
                    },
                });
            }
        }

        // Compute metrics
        let breaking_count = contract_changes.iter().filter(|c| c.breaking).count();
        let tests_invalid = test_implications.iter().filter(|t| !t.still_valid).count();
        let risk_score = compute_risk_score(
            breaking_count,
            affected_entities.len(),
            tests_invalid,
        );
        let risk = if risk_score > 0.7 {
            "high"
        } else if risk_score > 0.4 {
            "medium"
        } else {
            "low"
        };

        // Generate suggestions
        let mut suggestions = Vec::new();
        if breaking_count > 0 {
            suggestions.push(format!(
                "Review {} breaking change(s) before committing",
                breaking_count
            ));
        }
        if tests_invalid > 0 {
            suggestions.push(format!(
                "Update {} test(s) to match new contract",
                tests_invalid
            ));
        }
        if affected_entities.len() > 5 {
            suggestions.push("Consider a phased rollout — many entities affected".into());
        }

        let summary = format!(
            "{} contract change(s), {} affected entit{}, {} test(s) impacted — risk: {}",
            contract_changes.len(),
            affected_entities.len(),
            if affected_entities.len() == 1 { "y" } else { "ies" },
            test_implications.len(),
            risk
        );

        let test_count = test_implications.len();
        let affected_count = traversal_results.len();

        Ok(WhatIfResult {
            summary,
            contract_changes,
            affected_entities,
            test_implications,
            breaking_changes,
            suggestions,
            metrics: WhatIfMetrics {
                affected_count,
                breaking_count,
                test_count,
                tests_invalid,
                risk_score,
                risk: risk.to_string(),
            },
        })
    }
}

// ================================================================
// Contract comparison helpers
// ================================================================

fn detect_param_changes(
    old_consumes: &[Relationship],
    new_params: &[ParameterInfo],
    changes: &mut Vec<ContractChange>,
) {
    let old_count = old_consumes.len();
    let new_count = new_params.len();

    if new_count > old_count {
        for param in &new_params[old_count..] {
            let is_optional = param.optional;
            changes.push(ContractChange {
                change_type: "consumes_added".into(),
                breaking: !is_optional,
                details: format!(
                    "New parameter '{}' of type '{}'{} ",
                    param.name,
                    param.type_name,
                    if is_optional { " (optional — non-breaking)" } else { " (required — breaking)" }
                ),
            });
        }
    }

    if old_count > new_count {
        for rel in &old_consumes[new_count..] {
            let param_name = rel
                .metadata
                .as_ref()
                .and_then(|m| m.get("param"))
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            changes.push(ContractChange {
                change_type: "consumes_removed".into(),
                breaking: true,
                details: format!("Removed parameter '{}'", param_name),
            });
        }
    }

    // Check for type changes in existing params
    for (i, rel) in old_consumes.iter().enumerate() {
        if i >= new_count {
            break;
        }
        let new_param = &new_params[i];
        let old_type = &rel.to_id;
        if *old_type != new_param.type_name {
            changes.push(ContractChange {
                change_type: "consumes_modified".into(),
                breaking: true,
                details: format!(
                    "Parameter '{}' type changed: '{}' → '{}'",
                    new_param.name, old_type, new_param.type_name
                ),
            });
        }
    }
}

fn detect_return_changes(
    old_produces: &[Relationship],
    new_return_type: &Option<String>,
    changes: &mut Vec<ContractChange>,
) {
    let old_return = old_produces.first().map(|r| r.to_id.as_str());
    let new_return = new_return_type.as_deref();

    if old_return != new_return {
        changes.push(ContractChange {
            change_type: "produces_changed".into(),
            breaking: true,
            details: format!(
                "Return type changed: '{}' → '{}'",
                old_return.unwrap_or("void"),
                new_return.unwrap_or("void")
            ),
        });
    }
}

fn detect_throws_changes(
    old_throws: &[Relationship],
    new_throws: &[String],
    changes: &mut Vec<ContractChange>,
) {
    let old_set: std::collections::HashSet<&str> =
        old_throws.iter().map(|r| r.to_id.as_str()).collect();
    let new_set: std::collections::HashSet<&str> =
        new_throws.iter().map(|s| s.as_str()).collect();

    for added in new_set.difference(&old_set) {
        changes.push(ContractChange {
            change_type: "throws_added".into(),
            breaking: true,
            details: format!("New thrown type: '{}'", added),
        });
    }

    for removed in old_set.difference(&new_set) {
        changes.push(ContractChange {
            change_type: "throws_removed".into(),
            breaking: false, // removing throws is non-breaking
            details: format!("Removed thrown type: '{}'", removed),
        });
    }
}

fn compute_risk_score(breaking_count: usize, affected_count: usize, tests_invalid: usize) -> f32 {
    let mut score: f32 = 0.0;

    // Breaking changes contribute heavily
    score += (breaking_count as f32 * 0.3).min(0.5);

    // Affected entities contribute moderately
    score += (affected_count as f32 * 0.05).min(0.3);

    // Invalid tests contribute
    score += (tests_invalid as f32 * 0.1).min(0.2);

    score.min(1.0)
}
