mod rust;
mod typescript;
pub(crate) mod snapshot;

pub use rust::RustRenderer;
pub use typescript::TypeScriptRenderer;
pub use snapshot::{SnapshotManager, DriftResult, DriftStatus};

use crate::error::Result;
use crate::model::Entity;

/// A language renderer produces file content from entities.
pub trait LanguageRenderer {
    /// Render entities into a complete file content string.
    ///
    /// `preamble` — shebangs, license headers, file-level directives
    /// `entities` — entities belonging to this file, ordered by name
    /// `imports` — import statements derived from relationships
    fn render(
        &self,
        preamble: Option<&str>,
        entities: &[&Entity],
        imports: &[ImportStatement],
    ) -> Result<String>;

    /// File extension this renderer produces (e.g., "ts", "rs").
    fn extension(&self) -> &str;
}

/// A computed import statement to be rendered.
#[derive(Debug, Clone)]
pub struct ImportStatement {
    pub source: String,   // e.g., "./auth" or "express"
    pub names: Vec<String>, // e.g., ["User", "AuthError"]
    pub is_default: bool,
}
