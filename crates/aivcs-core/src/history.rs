use crate::error::Result;
use crate::model::*;
use crate::storage::Storage;

/// A diff between two versions of an entity.
#[derive(Debug, Clone)]
pub struct EntityDiff {
    pub entity_id: String,
    pub entity_name: String,
    pub change_type: ChangeType,
    pub old_source: Option<String>,
    pub new_source: Option<String>,
    pub old_state: Option<EntityState>,
    pub new_state: Option<EntityState>,
    pub old_name: Option<String>,
    pub new_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeType {
    Added,
    Modified,
    Renamed,
    StateChanged,
    Deleted,
}

/// Diff the current entity state against its most recent snapshot.
pub async fn diff_entity(storage: &dyn Storage, entity_id: &str) -> Result<Option<EntityDiff>> {
    let entity = match storage.get_entity(entity_id).await? {
        Some(e) => e,
        None => return Ok(None),
    };

    let snapshots = storage.get_entity_snapshots(entity_id).await?;

    if snapshots.is_empty() {
        // New entity — no previous snapshot
        return Ok(Some(EntityDiff {
            entity_id: entity.id.clone(),
            entity_name: entity.name.clone(),
            change_type: ChangeType::Added,
            old_source: None,
            new_source: entity.source.clone(),
            old_state: None,
            new_state: Some(entity.state.clone()),
            old_name: None,
            new_name: Some(entity.name.clone()),
        }));
    }

    let latest = &snapshots[0]; // ordered DESC by snapshot_at

    // Check for changes
    let source_changed = latest.source != entity.source;
    let state_changed = latest.state != entity.state;
    let name_changed = latest.name != entity.name;

    if !source_changed && !state_changed && !name_changed {
        return Ok(None); // No changes
    }

    let change_type = if name_changed {
        ChangeType::Renamed
    } else if source_changed {
        ChangeType::Modified
    } else {
        ChangeType::StateChanged
    };

    Ok(Some(EntityDiff {
        entity_id: entity.id.clone(),
        entity_name: entity.name.clone(),
        change_type,
        old_source: latest.source.clone(),
        new_source: entity.source.clone(),
        old_state: Some(latest.state.clone()),
        new_state: Some(entity.state.clone()),
        old_name: Some(latest.name.clone()),
        new_name: Some(entity.name.clone()),
    }))
}

/// Diff two specific snapshots of the same entity.
pub fn diff_snapshots(older: &EntitySnapshot, newer: &EntitySnapshot) -> EntityDiff {
    let source_changed = older.source != newer.source;
    let state_changed = older.state != newer.state;
    let name_changed = older.name != newer.name;

    let change_type = if name_changed {
        ChangeType::Renamed
    } else if source_changed {
        ChangeType::Modified
    } else if state_changed {
        ChangeType::StateChanged
    } else {
        ChangeType::Modified // Shouldn't happen, but safe fallback
    };

    EntityDiff {
        entity_id: newer.entity_id.clone(),
        entity_name: newer.name.clone(),
        change_type,
        old_source: older.source.clone(),
        new_source: newer.source.clone(),
        old_state: Some(older.state.clone()),
        new_state: Some(newer.state.clone()),
        old_name: Some(older.name.clone()),
        new_name: Some(newer.name.clone()),
    }
}

/// Get the history of an entity (all snapshots + current diff).
pub async fn entity_history(
    storage: &dyn Storage,
    entity_id: &str,
) -> Result<Vec<EntityDiff>> {
    let snapshots = storage.get_entity_snapshots(entity_id).await?;
    let mut diffs = Vec::new();

    // Diff between consecutive snapshots (oldest to newest)
    let reversed: Vec<_> = snapshots.iter().rev().collect();
    for window in reversed.windows(2) {
        diffs.push(diff_snapshots(window[0], window[1]));
    }

    // Diff current state against latest snapshot
    if let Some(current_diff) = diff_entity(storage, entity_id).await? {
        diffs.push(current_diff);
    }

    Ok(diffs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diff_snapshots_source_changed() {
        let older = EntitySnapshot {
            id: "snap_1".into(),
            entity_id: "ent_1".into(),
            chain_id: "chain_1".into(),
            name: "foo".into(),
            kind: EntityKind::Function,
            state: EntityState::Implemented,
            source: Some("fn foo() {}".into()),
            file_path: Some("src/lib.rs".into()),
            version_ns: None,
            intent: None,
            snapshot_at: 1000,
        };
        let newer = EntitySnapshot {
            id: "snap_2".into(),
            entity_id: "ent_1".into(),
            chain_id: "chain_2".into(),
            name: "foo".into(),
            kind: EntityKind::Function,
            state: EntityState::Implemented,
            source: Some("fn foo() { 42 }".into()),
            file_path: Some("src/lib.rs".into()),
            version_ns: None,
            intent: None,
            snapshot_at: 2000,
        };

        let diff = diff_snapshots(&older, &newer);
        assert_eq!(diff.change_type, ChangeType::Modified);
        assert_eq!(diff.old_source.as_deref(), Some("fn foo() {}"));
        assert_eq!(diff.new_source.as_deref(), Some("fn foo() { 42 }"));
    }

    #[test]
    fn test_diff_snapshots_renamed() {
        let older = EntitySnapshot {
            id: "snap_1".into(),
            entity_id: "ent_1".into(),
            chain_id: "chain_1".into(),
            name: "old_name".into(),
            kind: EntityKind::Function,
            state: EntityState::Implemented,
            source: Some("fn old_name() {}".into()),
            file_path: None,
            version_ns: None,
            intent: None,
            snapshot_at: 1000,
        };
        let newer = EntitySnapshot {
            id: "snap_2".into(),
            entity_id: "ent_1".into(),
            chain_id: "chain_2".into(),
            name: "new_name".into(),
            kind: EntityKind::Function,
            state: EntityState::Implemented,
            source: Some("fn new_name() {}".into()),
            file_path: None,
            version_ns: None,
            intent: None,
            snapshot_at: 2000,
        };

        let diff = diff_snapshots(&older, &newer);
        assert_eq!(diff.change_type, ChangeType::Renamed);
        assert_eq!(diff.old_name.as_deref(), Some("old_name"));
        assert_eq!(diff.new_name.as_deref(), Some("new_name"));
    }

    #[test]
    fn test_diff_snapshots_state_changed() {
        let older = EntitySnapshot {
            id: "snap_1".into(),
            entity_id: "ent_1".into(),
            chain_id: "chain_1".into(),
            name: "foo".into(),
            kind: EntityKind::Function,
            state: EntityState::Defined,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
            snapshot_at: 1000,
        };
        let newer = EntitySnapshot {
            id: "snap_2".into(),
            entity_id: "ent_1".into(),
            chain_id: "chain_2".into(),
            name: "foo".into(),
            kind: EntityKind::Function,
            state: EntityState::Implemented,
            source: None,
            file_path: None,
            version_ns: None,
            intent: None,
            snapshot_at: 2000,
        };

        let diff = diff_snapshots(&older, &newer);
        assert_eq!(diff.change_type, ChangeType::StateChanged);
    }
}
