pub mod plain;
pub mod rust;
pub mod typescript;
mod type_string;

pub use plain::PlainParser;
pub use rust::RustParser;
pub use typescript::TypeScriptParser;
pub use type_string::{parse_type_string, TypeStringInfo};

use std::path::Path;

use crate::error::Result;
use crate::model::{EntityKind, ParseResult, ExtractionResult};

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

    /// The entity kind to create for the top-level file entity.
    /// Code parsers return Module; non-code parsers return File.
    fn file_entity_kind(&self) -> EntityKind {
        EntityKind::Module
    }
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

    // Remove extension (known code extensions first, then any extension)
    let without_ext = stripped
        .strip_suffix(".ts")
        .or_else(|| stripped.strip_suffix(".tsx"))
        .or_else(|| stripped.strip_suffix(".rs"))
        .or_else(|| {
            // Strip any extension (last dot segment) for non-code files
            stripped.rfind('.').map(|i| &stripped[..i])
        })
        .unwrap_or(stripped);

    // Handle index/mod files — strip the trailing /index, /mod, /lib
    let without_index = without_ext
        .strip_suffix("/index")
        .or_else(|| without_ext.strip_suffix("/mod"))
        .or_else(|| without_ext.strip_suffix("/lib"))
        .unwrap_or(without_ext);

    // Handle top-level lib.rs/mod.rs — becomes the directory name or "lib"
    let without_index = if without_index == "lib" || without_index == "mod" {
        "lib"
    } else {
        without_index
    };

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
        // Rust paths
        assert_eq!(module_name_from_path(Path::new("src/parser/mod.rs")), "parser");
        assert_eq!(module_name_from_path(Path::new("src/lib.rs")), "lib");
        assert_eq!(module_name_from_path(Path::new("src/parser/rust.rs")), "parser.rust");
        assert_eq!(module_name_from_path(Path::new("src/main.rs")), "main");
        // Non-code files (arbitrary extensions)
        assert_eq!(module_name_from_path(Path::new("terraform/main.tf")), "terraform.main");
        assert_eq!(module_name_from_path(Path::new("docker-compose.yaml")), "docker-compose");
        assert_eq!(module_name_from_path(Path::new("Dockerfile")), "Dockerfile");
        assert_eq!(module_name_from_path(Path::new("src/config.json")), "config");
    }
}
