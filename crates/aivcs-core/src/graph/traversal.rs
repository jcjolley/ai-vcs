use std::collections::{HashSet, VecDeque};

use crate::error::Result;
use crate::model::*;
use crate::storage::SqliteStorage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraversalDirection {
    Outgoing,
    Incoming,
    Both,
}

#[derive(Debug, Clone)]
pub struct TraversalResult {
    pub entity_id: String,
    pub entity_name: String,
    pub depth: u32,
    pub path: Vec<String>, // IDs from root to this node
    pub relationship_type: Option<RelationshipType>,
}

pub struct GraphTraversal<'a> {
    storage: &'a SqliteStorage,
}

impl<'a> GraphTraversal<'a> {
    pub fn new(storage: &'a SqliteStorage) -> Self {
        Self { storage }
    }

    /// BFS traversal from an entity, following relationships in the given direction.
    /// Optionally filter by relationship types.
    pub fn traverse(
        &self,
        start_id: &str,
        direction: TraversalDirection,
        max_depth: u32,
        filter_types: Option<&[RelationshipType]>,
    ) -> Result<Vec<TraversalResult>> {
        let mut visited = HashSet::new();
        let mut results = Vec::new();
        let mut queue: VecDeque<(String, u32, Vec<String>, Option<RelationshipType>)> =
            VecDeque::new();

        visited.insert(start_id.to_string());
        queue.push_back((start_id.to_string(), 0, vec![start_id.to_string()], None));

        while let Some((current_id, depth, path, rel_type)) = queue.pop_front() {
            if depth > 0 {
                let entity = self.storage.get_entity(&current_id)?;
                let name = entity
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| current_id.clone());
                results.push(TraversalResult {
                    entity_id: current_id.clone(),
                    entity_name: name,
                    depth,
                    path: path.clone(),
                    relationship_type: rel_type,
                });
            }

            if depth >= max_depth {
                continue;
            }

            let neighbors = self.get_neighbors(&current_id, direction, filter_types)?;
            for (neighbor_id, neighbor_rel_type) in neighbors {
                if visited.insert(neighbor_id.clone()) {
                    let mut new_path = path.clone();
                    new_path.push(neighbor_id.clone());
                    queue.push_back((neighbor_id, depth + 1, new_path, Some(neighbor_rel_type)));
                }
            }
        }

        Ok(results)
    }

    /// Get entities that consume or produce a given type.
    pub fn entities_consuming_type(&self, type_id: &str) -> Result<Vec<(Entity, Relationship)>> {
        let rels = self.storage.get_relationships_to(type_id)?;
        let mut results = Vec::new();
        for rel in rels {
            if rel.rel_type == RelationshipType::Consumes {
                if let Some(entity) = self.storage.get_entity(&rel.from_id)? {
                    results.push((entity, rel));
                }
            }
        }
        Ok(results)
    }

    pub fn entities_producing_type(&self, type_id: &str) -> Result<Vec<(Entity, Relationship)>> {
        let rels = self.storage.get_relationships_to(type_id)?;
        let mut results = Vec::new();
        for rel in rels {
            if rel.rel_type == RelationshipType::Produces {
                if let Some(entity) = self.storage.get_entity(&rel.from_id)? {
                    results.push((entity, rel));
                }
            }
        }
        Ok(results)
    }

    /// Get the full data flow for an entity: what it consumes, produces, throws.
    pub fn entity_data_flow(
        &self,
        entity_id: &str,
    ) -> Result<(Vec<Relationship>, Vec<Relationship>, Vec<Relationship>)> {
        let outgoing = self.storage.get_relationships_from(entity_id)?;
        let consumes: Vec<_> = outgoing
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Consumes)
            .cloned()
            .collect();
        let produces: Vec<_> = outgoing
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Produces)
            .cloned()
            .collect();
        let throws: Vec<_> = outgoing
            .iter()
            .filter(|r| r.rel_type == RelationshipType::Throws)
            .cloned()
            .collect();
        Ok((consumes, produces, throws))
    }

    /// Get all callers of an entity.
    pub fn callers_of(&self, entity_id: &str) -> Result<Vec<Entity>> {
        let incoming = self.storage.get_relationships_to(entity_id)?;
        let mut callers = Vec::new();
        for rel in incoming {
            if rel.rel_type == RelationshipType::Calls {
                if let Some(entity) = self.storage.get_entity(&rel.from_id)? {
                    callers.push(entity);
                }
            }
        }
        Ok(callers)
    }

    /// Get all entities tested by a test entity.
    pub fn tested_by(&self, entity_id: &str) -> Result<Vec<Entity>> {
        let incoming = self.storage.get_relationships_to(entity_id)?;
        let mut tests = Vec::new();
        for rel in incoming {
            if rel.rel_type == RelationshipType::TestedBy {
                if let Some(entity) = self.storage.get_entity(&rel.from_id)? {
                    tests.push(entity);
                }
            }
        }
        Ok(tests)
    }

    fn get_neighbors(
        &self,
        entity_id: &str,
        direction: TraversalDirection,
        filter_types: Option<&[RelationshipType]>,
    ) -> Result<Vec<(String, RelationshipType)>> {
        let mut neighbors = Vec::new();

        if matches!(direction, TraversalDirection::Outgoing | TraversalDirection::Both) {
            for rel in self.storage.get_relationships_from(entity_id)? {
                if filter_types.map_or(true, |types| types.contains(&rel.rel_type)) {
                    neighbors.push((rel.to_id, rel.rel_type));
                }
            }
        }

        if matches!(direction, TraversalDirection::Incoming | TraversalDirection::Both) {
            for rel in self.storage.get_relationships_to(entity_id)? {
                if filter_types.map_or(true, |types| types.contains(&rel.rel_type)) {
                    neighbors.push((rel.from_id, rel.rel_type));
                }
            }
        }

        Ok(neighbors)
    }
}
