use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::{AivcsError, Result};
use crate::model::*;
use crate::storage::Storage;

use super::{ImportStatement, LanguageRenderer};

/// Drift detection result for a single file.
#[derive(Debug, Clone)]
pub struct DriftResult {
    pub file_path: String,
    pub status: DriftStatus,
    pub snapshot_hash: String,
    pub disk_hash: Option<String>,
}

/// Status of a file relative to its snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriftStatus {
    /// File on disk matches snapshot.
    Clean,
    /// File on disk differs from snapshot.
    Drifted,
    /// Snapshot exists but file not on disk.
    Missing,
    /// File on disk but no snapshot exists.
    Untracked,
}

/// Manages file snapshots: rendering, materialization, and drift detection.
pub struct SnapshotManager<'a> {
    storage: &'a dyn Storage,
    project_root: &'a Path,
}

impl<'a> SnapshotManager<'a> {
    pub fn new(storage: &'a dyn Storage, project_root: &'a Path) -> Self {
        Self {
            storage,
            project_root,
        }
    }

    /// Render a file and store the snapshot (does NOT write to disk).
    pub async fn render_file(
        &self,
        file_path: &str,
        renderer: &dyn LanguageRenderer,
        preamble: Option<&str>,
        imports: &[ImportStatement],
    ) -> Result<FileSnapshot> {
        // Get all entities for this file
        let entities = self.storage.get_entities_for_file(file_path).await?;

        if entities.is_empty() {
            return Err(AivcsError::ValidationFailed(format!(
                "no entities found for file: {}",
                file_path
            )));
        }

        // Filter to only entities with source (skip DEFINED-only entities)
        let entity_refs: Vec<&Entity> = entities
            .iter()
            .filter(|e| e.source.is_some())
            .collect();

        // Render
        let content = renderer.render(preamble, &entity_refs, imports)?;
        let hash = hash_content(&content);
        let now = chrono::Utc::now().timestamp_millis();

        let snapshot = FileSnapshot {
            file_path: file_path.to_string(),
            content,
            hash,
            preamble: preamble.map(|s| s.to_string()),
            state: FileState::SnapshotOnly,
            generated: true,
            rendered_at: now,
            materialized_at: None,
        };

        // Store snapshot
        self.storage.upsert_file_snapshot(&snapshot).await?;

        Ok(snapshot)
    }

    /// Materialize a snapshot: write the content to disk.
    pub async fn materialize(&self, file_path: &str) -> Result<()> {
        let snapshot = self
            .storage
            .get_file_snapshot(file_path).await?
            .ok_or_else(|| {
                AivcsError::SnapshotNotFound(file_path.to_string())
            })?;

        let full_path = self.project_root.join(file_path);

        // Create parent directories if needed
        if let Some(parent) = full_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        // Write content
        tokio::fs::write(&full_path, &snapshot.content).await?;

        // Update snapshot state
        let now = chrono::Utc::now().timestamp_millis();
        self.storage.update_file_snapshot_state(
            file_path,
            FileState::Materialized,
            Some(now),
        ).await?;

        Ok(())
    }

    /// Materialize all snapshots that are in SnapshotOnly state.
    pub async fn materialize_all(&self) -> Result<Vec<String>> {
        let snapshots = self
            .storage
            .list_file_snapshots(Some(FileState::SnapshotOnly)).await?;

        let mut materialized = Vec::new();
        for snapshot in &snapshots {
            self.materialize(&snapshot.file_path).await?;
            materialized.push(snapshot.file_path.clone());
        }

        Ok(materialized)
    }

    /// Check a single file for drift.
    pub async fn check_drift(&self, file_path: &str) -> Result<DriftResult> {
        let snapshot = match self.storage.get_file_snapshot(file_path).await? {
            Some(s) => s,
            None => {
                let full_path = self.project_root.join(file_path);
                return Ok(if full_path.exists() {
                    DriftResult {
                        file_path: file_path.to_string(),
                        status: DriftStatus::Untracked,
                        snapshot_hash: String::new(),
                        disk_hash: None,
                    }
                } else {
                    DriftResult {
                        file_path: file_path.to_string(),
                        status: DriftStatus::Missing,
                        snapshot_hash: String::new(),
                        disk_hash: None,
                    }
                });
            }
        };

        let full_path = self.project_root.join(file_path);

        if !full_path.exists() {
            // File was materialized but deleted from disk
            if snapshot.state == FileState::Materialized {
                self.storage.update_file_snapshot_state(
                    file_path,
                    FileState::Missing,
                    snapshot.materialized_at,
                ).await?;
            }
            return Ok(DriftResult {
                file_path: file_path.to_string(),
                status: DriftStatus::Missing,
                snapshot_hash: snapshot.hash,
                disk_hash: None,
            });
        }

        // Read file and compare hash
        let disk_content = tokio::fs::read_to_string(&full_path).await?;
        let disk_hash = hash_content(&disk_content);

        if disk_hash == snapshot.hash {
            Ok(DriftResult {
                file_path: file_path.to_string(),
                status: DriftStatus::Clean,
                snapshot_hash: snapshot.hash,
                disk_hash: Some(disk_hash),
            })
        } else {
            // Mark as drifted in DB
            self.storage.update_file_snapshot_state(
                file_path,
                FileState::Drifted,
                snapshot.materialized_at,
            ).await?;

            Ok(DriftResult {
                file_path: file_path.to_string(),
                status: DriftStatus::Drifted,
                snapshot_hash: snapshot.hash,
                disk_hash: Some(disk_hash),
            })
        }
    }

    /// Check all materialized files for drift.
    pub async fn check_all_drift(&self) -> Result<Vec<DriftResult>> {
        let snapshots = self
            .storage
            .list_file_snapshots(Some(FileState::Materialized)).await?;

        let mut results = Vec::new();
        for snapshot in &snapshots {
            results.push(self.check_drift(&snapshot.file_path).await?);
        }

        Ok(results)
    }

    /// Get all drifted files (blocks commit until resolved).
    pub async fn get_drifted_files(&self) -> Result<Vec<FileSnapshot>> {
        self.storage.list_file_snapshots(Some(FileState::Drifted)).await
    }
}

/// Compute SHA-256 hash of content, returning hex string.
pub fn hash_content(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_content_deterministic() {
        let h1 = hash_content("hello world");
        let h2 = hash_content("hello world");
        assert_eq!(h1, h2);
    }

    #[test]
    fn test_hash_content_different() {
        let h1 = hash_content("hello");
        let h2 = hash_content("world");
        assert_ne!(h1, h2);
    }

    #[test]
    fn test_hash_content_is_sha256() {
        let h = hash_content("test");
        assert_eq!(h.len(), 64); // SHA-256 = 32 bytes = 64 hex chars
    }
}
