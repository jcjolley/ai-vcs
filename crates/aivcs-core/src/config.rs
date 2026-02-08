//! Configuration for AI-VCS projects.
//!
//! Reads from `.aivcs/config.toml` in the project root.

use std::path::Path;

use crate::error::{AivcsError, Result};

/// Top-level project configuration.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct AivcsConfig {
    pub project: ProjectConfig,
    pub storage: StorageConfig,
    #[serde(default)]
    pub languages: std::collections::HashMap<String, LanguageConfig>,
    #[serde(default)]
    pub embedding: Option<EmbeddingConfig>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct ProjectConfig {
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct StorageConfig {
    /// Storage backend: "sqlite" (default) or "postgresql"
    #[serde(default = "default_backend")]
    pub backend: String,
    /// Path to SQLite database (relative to project root)
    #[serde(default = "default_db_path")]
    pub db_path: String,
    /// PostgreSQL connection string (when backend = "postgresql")
    pub connection: Option<String>,
    /// PostgreSQL schema name (default: "aivcs")
    #[serde(default = "default_schema")]
    pub schema: String,
}

fn default_backend() -> String {
    "sqlite".to_string()
}

fn default_db_path() -> String {
    ".aivcs/aivcs.db".to_string()
}

fn default_schema() -> String {
    "aivcs".to_string()
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct LanguageConfig {
    pub source_root: Option<String>,
    pub file_extensions: Option<Vec<String>>,
    pub test_command: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct EmbeddingConfig {
    pub backend: Option<String>,
    pub model: Option<String>,
    pub dimension: Option<usize>,
}

impl AivcsConfig {
    /// Load config from `.aivcs/config.toml` in the given project root.
    pub fn load(project_root: &Path) -> Result<Self> {
        let config_path = project_root.join(".aivcs/config.toml");
        if !config_path.exists() {
            return Err(AivcsError::NotInitialized(
                project_root.display().to_string(),
            ));
        }

        let content = std::fs::read_to_string(&config_path)?;
        let config: AivcsConfig = toml::from_str(&content).map_err(|e| {
            AivcsError::InvalidConfig(format!("failed to parse config.toml: {}", e))
        })?;

        Ok(config)
    }

    /// Check if this project uses PostgreSQL backend.
    pub fn is_postgresql(&self) -> bool {
        self.storage.backend == "postgresql"
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            backend: default_backend(),
            db_path: default_db_path(),
            connection: None,
            schema: default_schema(),
        }
    }
}
