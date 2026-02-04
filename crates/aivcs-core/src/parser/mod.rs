pub mod typescript;
mod type_string;

pub use typescript::TypeScriptParser;
pub use type_string::{parse_type_string, TypeStringInfo};

use std::path::Path;

use crate::error::Result;
use crate::model::{ParseResult, ExtractionResult};

/// Trait for language-specific parsers.
/// Each implementation handles one source language (TypeScript, Rust, etc.)
pub trait LanguageParser {
    /// Parse source code into entities, imports, and exports.
    /// `file_path` is used for qualified naming (e.g., "src/auth/login.ts" → module "auth.login").
    fn parse(&self, source: &str, file_path: &Path) -> Result<ParseResult>;

    /// Second pass: extract type graph (TypeNodes + Relationships) from parse result.
    fn extract_data_flow(&self, result: &ParseResult) -> ExtractionResult;

    /// Language identifier (e.g., "typescript", "rust").
    fn language_id(&self) -> &str;
}

/// Infer a module name from a file path.
/// `src/auth/login.ts` → `auth.login`
/// `src/auth/index.ts` → `auth`
/// `login.ts` → `login`
pub fn module_name_from_path(file_path: &Path) -> String {
    let path_str = file_path.to_string_lossy();

    // Strip known source roots
    let stripped = path_str
        .strip_prefix("src/")
        .or_else(|| path_str.strip_prefix("lib/"))
        .unwrap_or(&path_str);

    // Remove extension
    let without_ext = stripped
        .strip_suffix(".ts")
        .or_else(|| stripped.strip_suffix(".tsx"))
        .or_else(|| stripped.strip_suffix(".rs"))
        .unwrap_or(stripped);

    // Handle index files — strip the trailing /index
    let without_index = without_ext
        .strip_suffix("/index")
        .unwrap_or(without_ext);

    // Convert path separators to dots
    without_index.replace('/', ".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_module_name_from_path() {
        assert_eq!(module_name_from_path(Path::new("src/auth/login.ts")), "auth.login");
        assert_eq!(module_name_from_path(Path::new("src/auth/index.ts")), "auth");
        assert_eq!(module_name_from_path(Path::new("src/utils.ts")), "utils");
        assert_eq!(module_name_from_path(Path::new("login.ts")), "login");
        assert_eq!(module_name_from_path(Path::new("src/deep/nested/module.ts")), "deep.nested.module");
    }
}
