use std::path::Path;

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::parser::LanguageParser;
use crate::storage::Storage;

use super::conflict;
use super::validation::validate_test_proves;

// ================================================================
// Input types
// ================================================================

/// Input for beginning a new chain.
#[derive(Debug, Clone)]
pub struct BeginInput {
    pub chain_type: ChainType,
    pub name: String,
    pub author: Option<String>,
}

/// Input for the DEFINE phase: create entity + ADR.
#[derive(Debug, Clone)]
pub struct DefineInput {
    pub entity_name: String,
    pub entity_kind: EntityKind,
    pub adr_type: AdrType,
    pub context: Option<String>,
    pub acceptance_criteria: Vec<String>,
    pub alternatives: Option<Vec<Alternative>>,
    pub consequences: Option<Vec<String>>,
    pub root_cause: Option<String>,
    pub file_path: Option<String>,
}

/// Input for the SPECIFY phase: provide test_proves.
#[derive(Debug, Clone)]
pub struct SpecifyInput {
    pub test_proves: Vec<String>,
}

/// Input for the IMPLEMENT phase: provide source code.
#[derive(Debug, Clone)]
pub struct ImplementInput {
    pub source: String,
    pub file_path: Option<String>,
    pub skip_tests: bool,
}

/// A savepoint captures the TransactionContext state for partial rollback.
#[derive(Debug, Clone)]
pub struct Savepoint {
    pub created_entities: Vec<String>,
    pub created_relationships: Vec<RelationshipKey>,
    pub created_adr: Option<String>,
    pub original_entities: std::collections::HashMap<String, Entity>,
}

// ================================================================
// Pipeline
// ================================================================

pub struct CommitPipeline<'a> {
    storage: &'a dyn Storage,
}

impl<'a> CommitPipeline<'a> {
    pub fn new(storage: &'a dyn Storage) -> Self {
        Self { storage }
    }

    /// Start a new chain and return a TransactionContext for tracking changes.
    pub async fn begin(&self, input: BeginInput) -> Result<TransactionContext> {
        let chain = self.storage.create_chain(ChainInput {
            chain_type: input.chain_type,
            name: input.name,
            author: input.author,
        }).await?;

        Ok(TransactionContext {
            chain,
            created_entities: Vec::new(),
            created_relationships: Vec::new(),
            created_adr: None,
            original_entities: std::collections::HashMap::new(),
        })
    }

    /// DEFINE phase: validate ADR input, create or get entity, create ADR,
    /// link ADR to chain, transition chain to SPECIFY.
    pub async fn define(
        &self,
        ctx: &mut TransactionContext,
        input: DefineInput,
    ) -> Result<(Entity, Adr)> {
        // Verify chain is in DEFINE phase
        if ctx.chain.phase != ChainPhase::Define {
            return Err(AivcsError::ChainPhaseInvalid {
                phase: ctx.chain.phase.as_str().to_string(),
                expected: "DEFINE".to_string(),
            });
        }

        // Validate acceptance_criteria non-empty
        if input.acceptance_criteria.is_empty() {
            return Err(AivcsError::AdrValidation {
                errors: vec!["acceptance_criteria must not be empty".into()],
            });
        }

        // Create or get entity
        let entity = match self
            .storage
            .get_entity_by_name(&input.entity_name, None).await?
        {
            Some(existing) => {
                // Save original state for rollback
                ctx.original_entities
                    .insert(existing.id.clone(), existing.clone());
                existing
            }
            None => {
                let entity = self.storage.create_entity(EntityInput {
                    name: input.entity_name,
                    kind: input.entity_kind,
                    parent_id: None,
                    source: None,
                    file_path: input.file_path,
                    version_ns: None,
                    intent: None,
                }).await?;
                ctx.created_entities.push(entity.id.clone());
                entity
            }
        };

        // Track entity in chain
        self.storage.add_chain_entity(&ctx.chain.id, &entity.id).await?;

        // Create ADR
        let adr = self.storage.create_adr(AdrInput {
            entity_id: entity.id.clone(),
            chain_id: ctx.chain.id.clone(),
            adr_type: input.adr_type,
            acceptance_criteria: input.acceptance_criteria,
            context: input.context,
            alternatives: input.alternatives,
            consequences: input.consequences,
            root_cause: input.root_cause,
        }).await?;

        ctx.created_adr = Some(adr.id.clone());

        // Link ADR to chain
        self.storage.set_chain_adr(&ctx.chain.id, &adr.id).await?;

        // Transition chain DEFINE → SPECIFY
        ctx.chain = self
            .storage
            .update_chain_phase(&ctx.chain.id, ChainPhase::Specify).await?;

        Ok((entity, adr))
    }

    /// SPECIFY phase: validate test_proves coverage, persist them,
    /// transition chain to IMPLEMENT.
    pub async fn specify(
        &self,
        ctx: &mut TransactionContext,
        input: SpecifyInput,
    ) -> Result<()> {
        // Verify chain is in SPECIFY phase
        if ctx.chain.phase != ChainPhase::Specify {
            return Err(AivcsError::ChainPhaseInvalid {
                phase: ctx.chain.phase.as_str().to_string(),
                expected: "SPECIFY".to_string(),
            });
        }

        // Get the ADR to validate against
        let adr_id = ctx
            .chain
            .adr_id
            .as_ref()
            .ok_or_else(|| AivcsError::ValidationFailed("chain has no ADR".into()))?;

        let adr = self
            .storage
            .get_adr(adr_id).await?
            .ok_or_else(|| AivcsError::AdrNotFound(adr_id.clone()))?;

        // Validate test_proves against acceptance criteria
        let assignments =
            validate_test_proves(&adr.acceptance_criteria, &input.test_proves)?;

        // Persist to test_proves table
        let prove_refs: Vec<(i32, String)> = assignments
            .iter()
            .map(|(ordinal, text)| (*ordinal, text.clone()))
            .collect();
        self.storage.create_test_proves(adr_id, &prove_refs).await?;

        // Transition chain SPECIFY → IMPLEMENT
        ctx.chain = self
            .storage
            .update_chain_phase(&ctx.chain.id, ChainPhase::Implement).await?;

        Ok(())
    }

    /// IMPLEMENT phase: parse source, extract data flow, update entity.
    /// Does NOT run tests (that's delegated to the caller/test runner integration).
    pub async fn implement(
        &self,
        ctx: &mut TransactionContext,
        input: ImplementInput,
        parser: &dyn LanguageParser,
    ) -> Result<Entity> {
        // Verify chain is in IMPLEMENT phase
        if ctx.chain.phase != ChainPhase::Implement {
            return Err(AivcsError::ChainPhaseInvalid {
                phase: ctx.chain.phase.as_str().to_string(),
                expected: "IMPLEMENT".to_string(),
            });
        }

        // Get the entity we're implementing (first entity in chain)
        let entity_ids = self.storage.get_chain_entities(&ctx.chain.id).await?;
        let entity_id = entity_ids
            .first()
            .ok_or_else(|| AivcsError::ValidationFailed("chain has no entities".into()))?;

        let entity = self
            .storage
            .get_entity(entity_id).await?
            .ok_or_else(|| AivcsError::EntityNotFound(entity_id.clone()))?;

        // Determine file path for parsing
        let file_path = input
            .file_path
            .as_deref()
            .or(entity.file_path.as_deref())
            .unwrap_or("src/unknown.ts");

        // Parse implementation source
        let parse_result = parser.parse(&input.source, Path::new(file_path))?;

        if parse_result.entities.is_empty() {
            return Err(AivcsError::NoEntitiesFound);
        }

        // Extract data flow (types + relationships)
        let extraction = parser.extract_data_flow(&parse_result);

        // Save original entity state if not already saved
        if !ctx.original_entities.contains_key(&entity.id) {
            ctx.original_entities
                .insert(entity.id.clone(), entity.clone());
        }

        // Delete old relationships from this entity (consumes, produces, throws, defines)
        let old_rels = self.storage.get_relationships_from(&entity.id).await?;
        for rel in &old_rels {
            if matches!(
                rel.rel_type,
                RelationshipType::Consumes
                    | RelationshipType::Produces
                    | RelationshipType::Throws
                    | RelationshipType::Defines
            ) {
                self.storage.delete_relationship(
                    &rel.from_id,
                    &rel.to_id,
                    rel.rel_type,
                    rel.ordinal,
                ).await?;
            }
        }

        // Upsert types
        for type_node in &extraction.types {
            if self.storage.get_type_node(&type_node.id).await?.is_none() {
                self.storage.create_type_node(TypeNodeInput {
                    id: type_node.id.clone(),
                    kind: type_node.kind,
                    language: type_node.language.clone(),
                    defined_by: type_node.defined_by.clone(),
                    package: type_node.package.clone(),
                    version: type_node.version.clone(),
                }).await?;
            }
        }

        // Create new relationships
        for rel in &extraction.relationships {
            // Skip duplicate relationships (idempotent)
            if self.storage.create_relationship(rel).await.is_ok() {
                ctx.created_relationships.push(RelationshipKey {
                    from_id: rel.from_id.clone(),
                    to_id: rel.to_id.clone(),
                    rel_type: rel.rel_type,
                    ordinal: rel.ordinal,
                });
            }
        }

        // Update entity source + state → IMPLEMENTED
        let new_state = if entity.state == EntityState::Defined
            || entity.state == EntityState::Specified
            || entity.state == EntityState::Failing
        {
            Some(EntityState::Implemented)
        } else {
            None
        };

        let updated = self.storage.update_entity(
            &entity.id,
            EntityUpdate {
                source: Some(Some(input.source)),
                state: new_state,
                file_path: input.file_path.map(Some),
                ..Default::default()
            },
        ).await?;

        Ok(updated)
    }

    /// COMMIT: check for conflicts, create snapshot, transition to COMMITTED.
    pub async fn commit(&self, ctx: &mut TransactionContext) -> Result<Chain> {
        // Verify chain is in IMPLEMENT phase
        if ctx.chain.phase != ChainPhase::Implement {
            return Err(AivcsError::ChainPhaseInvalid {
                phase: ctx.chain.phase.as_str().to_string(),
                expected: "IMPLEMENT".to_string(),
            });
        }

        // Run conflict detection
        let conflict_result = conflict::detect_conflicts(
            self.storage,
            &ctx.chain.id,
            ctx.chain.base_version,
        ).await?;

        if conflict_result.has_conflict {
            // Transition to BLOCKED
            ctx.chain = self
                .storage
                .update_chain_phase(&ctx.chain.id, ChainPhase::Blocked).await?;
            return Err(AivcsError::ChainConflict {
                conflicting: conflict_result.conflicting_entity_ids,
            });
        }

        // Create entity snapshots for all entities in this chain
        let entity_ids = self.storage.get_chain_entities(&ctx.chain.id).await?;
        for eid in &entity_ids {
            if let Some(entity) = self.storage.get_entity(eid).await? {
                self.storage
                    .create_entity_snapshot(&entity, &ctx.chain.id).await?;
            }
        }

        // Transition chain → COMMITTED (this also increments version)
        ctx.chain = self
            .storage
            .update_chain_phase(&ctx.chain.id, ChainPhase::Committed).await?;

        Ok(ctx.chain.clone())
    }

    /// Rollback: undo all changes tracked by the TransactionContext.
    pub async fn rollback(&self, ctx: &mut TransactionContext) -> Result<()> {
        // Delete created relationships
        for rk in ctx.created_relationships.drain(..) {
            let _ = self.storage.delete_relationship(
                &rk.from_id,
                &rk.to_id,
                rk.rel_type,
                rk.ordinal,
            ).await;
        }

        // Delete created entities
        for eid in ctx.created_entities.drain(..) {
            let _ = self.storage.delete_entity(&eid).await;
        }

        // Restore original entity states
        for (id, original) in ctx.original_entities.drain() {
            let _ = self.storage.update_entity(
                &id,
                EntityUpdate {
                    name: Some(original.name),
                    kind: Some(original.kind),
                    parent_id: Some(original.parent_id),
                    source: Some(original.source),
                    state: Some(original.state),
                    version_ns: Some(original.version_ns),
                    file_path: Some(original.file_path),
                    intent: Some(original.intent),
                    leading_comments: Some(original.leading_comments),
                    trailing_comments: Some(original.trailing_comments),
                },
            ).await;
        }

        // Delete created ADR
        if let Some(adr_id) = ctx.created_adr.take() {
            let _ = self.storage.delete_adr(&adr_id).await;
        }

        // Transition chain → ABANDONED
        if !ctx.chain.phase.is_terminal() {
            ctx.chain = self
                .storage
                .update_chain_phase(&ctx.chain.id, ChainPhase::Abandoned).await?;
        }

        Ok(())
    }

    /// Abandon a chain (same as rollback but named for API clarity).
    pub async fn abandon(&self, ctx: &mut TransactionContext) -> Result<()> {
        self.rollback(ctx).await
    }

    /// Create a savepoint capturing the current TransactionContext state.
    pub fn create_savepoint(ctx: &TransactionContext) -> Savepoint {
        Savepoint {
            created_entities: ctx.created_entities.clone(),
            created_relationships: ctx.created_relationships.clone(),
            created_adr: ctx.created_adr.clone(),
            original_entities: ctx.original_entities.clone(),
        }
    }

    /// Rollback to a savepoint: undo only the delta (changes made after the savepoint).
    pub async fn rollback_to_savepoint(
        &self,
        ctx: &mut TransactionContext,
        savepoint: &Savepoint,
    ) -> Result<()> {
        // Find entities created after savepoint
        let new_entities: Vec<String> = ctx
            .created_entities
            .iter()
            .filter(|e| !savepoint.created_entities.contains(e))
            .cloned()
            .collect();

        // Find relationships created after savepoint
        let new_rels: Vec<RelationshipKey> = ctx
            .created_relationships
            .iter()
            .filter(|r| !savepoint.created_relationships.contains(r))
            .cloned()
            .collect();

        // Delete the delta
        for rk in &new_rels {
            let _ = self.storage.delete_relationship(
                &rk.from_id,
                &rk.to_id,
                rk.rel_type,
                rk.ordinal,
            ).await;
        }

        for eid in &new_entities {
            let _ = self.storage.delete_entity(eid).await;
        }

        // Restore entities that were modified after the savepoint but existed at savepoint time
        for (id, original) in &ctx.original_entities {
            if !savepoint.original_entities.contains_key(id) {
                // This entity was first modified after the savepoint — restore it
                let _ = self.storage.update_entity(
                    id,
                    EntityUpdate {
                        name: Some(original.name.clone()),
                        kind: Some(original.kind),
                        parent_id: Some(original.parent_id.clone()),
                        source: Some(original.source.clone()),
                        state: Some(original.state),
                        version_ns: Some(original.version_ns.clone()),
                        file_path: Some(original.file_path.clone()),
                        intent: Some(original.intent.clone()),
                        leading_comments: Some(original.leading_comments.clone()),
                        trailing_comments: Some(original.trailing_comments.clone()),
                    },
                ).await;
            }
        }

        // Restore context to savepoint state
        ctx.created_entities = savepoint.created_entities.clone();
        ctx.created_relationships = savepoint.created_relationships.clone();
        // Keep original_entities from savepoint
        ctx.original_entities = savepoint.original_entities.clone();

        Ok(())
    }

    /// Rebase a BLOCKED chain: update base_version, transition BLOCKED → IMPLEMENT.
    pub async fn rebase(&self, ctx: &mut TransactionContext) -> Result<()> {
        if ctx.chain.phase != ChainPhase::Blocked {
            return Err(AivcsError::ChainPhaseInvalid {
                phase: ctx.chain.phase.as_str().to_string(),
                expected: "BLOCKED".to_string(),
            });
        }

        let current_version = self.storage.get_version().await?;
        self.storage
            .update_chain_base_version(&ctx.chain.id, current_version).await?;

        // Transition BLOCKED → IMPLEMENT
        ctx.chain = self
            .storage
            .update_chain_phase(&ctx.chain.id, ChainPhase::Implement).await?;

        // Update the context's chain base_version
        ctx.chain.base_version = current_version;

        Ok(())
    }

    /// Exploration chain shortcut: begin in IMPLEMENT phase, skip DEFINE/SPECIFY.
    pub async fn begin_exploration(&self, name: &str) -> Result<TransactionContext> {
        self.begin(BeginInput {
            chain_type: ChainType::Exploration,
            name: name.to_string(),
            author: None,
        }).await
    }

    /// Exploration implement: directly implement without ADR/tests ceremony.
    pub async fn exploration_implement(
        &self,
        ctx: &mut TransactionContext,
        entity_name: &str,
        entity_kind: EntityKind,
        source: &str,
        file_path: Option<&str>,
        parser: &dyn LanguageParser,
    ) -> Result<Entity> {
        // Verify this is an exploration chain
        if ctx.chain.chain_type != ChainType::Exploration {
            return Err(AivcsError::NotExplorationChain(ctx.chain.id.clone()));
        }

        // Create or get entity
        let entity = match self.storage.get_entity_by_name(entity_name, None).await? {
            Some(existing) => {
                ctx.original_entities
                    .insert(existing.id.clone(), existing.clone());
                existing
            }
            None => {
                let entity = self.storage.create_entity(EntityInput {
                    name: entity_name.to_string(),
                    kind: entity_kind,
                    parent_id: None,
                    source: None,
                    file_path: file_path.map(|s| s.to_string()),
                    version_ns: None,
                    intent: None,
                }).await?;
                ctx.created_entities.push(entity.id.clone());
                entity
            }
        };

        // Track entity in chain
        self.storage.add_chain_entity(&ctx.chain.id, &entity.id).await?;

        // Run implement
        self.implement(
            ctx,
            ImplementInput {
                source: source.to_string(),
                file_path: file_path.map(|s| s.to_string()),
                skip_tests: true,
            },
            parser,
        ).await
    }
}
