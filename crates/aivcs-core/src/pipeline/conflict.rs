use crate::error::Result;
use crate::storage::Storage;

/// What kind of conflict was detected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictKind {
    /// Another chain committed changes to overlapping entities after our base_version.
    StaleBase,
    /// Another in-flight chain is touching the same entities.
    ActiveOverlap,
}

/// Result of conflict detection.
#[derive(Debug, Clone)]
pub struct ConflictResult {
    pub has_conflict: bool,
    pub kind: Option<ConflictKind>,
    pub conflicting_entity_ids: Vec<String>,
}

impl ConflictResult {
    pub fn none() -> Self {
        Self {
            has_conflict: false,
            kind: None,
            conflicting_entity_ids: Vec::new(),
        }
    }
}

/// Run both conflict checks for a chain.
/// Returns the first conflict found (version-based takes priority).
pub async fn detect_conflicts(
    storage: &dyn Storage,
    chain_id: &str,
    base_version: i64,
) -> Result<ConflictResult> {
    // Check 1: Version-based — has anything committed since we started?
    let version_conflicts = storage.detect_version_conflicts(chain_id, base_version).await?;
    if !version_conflicts.is_empty() {
        return Ok(ConflictResult {
            has_conflict: true,
            kind: Some(ConflictKind::StaleBase),
            conflicting_entity_ids: version_conflicts,
        });
    }

    // Check 2: Active overlap — is another in-flight chain touching our entities?
    let active_conflicts = storage.detect_active_conflicts(chain_id).await?;
    if !active_conflicts.is_empty() {
        return Ok(ConflictResult {
            has_conflict: true,
            kind: Some(ConflictKind::ActiveOverlap),
            conflicting_entity_ids: active_conflicts,
        });
    }

    Ok(ConflictResult::none())
}
