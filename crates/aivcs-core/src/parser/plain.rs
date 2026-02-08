use std::path::Path;

use crate::error::Result;
use crate::model::*;

use super::LanguageParser;

/// Parser for non-code files (config, infrastructure, documentation, etc.).
/// Creates no child entities — the file itself is tracked as a single File entity.
pub struct PlainParser;

impl LanguageParser for PlainParser {
    fn parse(&self, _source: &str, _file_path: &Path) -> Result<ParseResult> {
        Ok(ParseResult {
            entities: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
        })
    }

    fn extract_data_flow(&self, _result: &ParseResult) -> ExtractionResult {
        ExtractionResult {
            entities: Vec::new(),
            types: Vec::new(),
            relationships: Vec::new(),
        }
    }

    fn language_id(&self) -> &str {
        "plain"
    }

    fn file_entity_kind(&self) -> EntityKind {
        EntityKind::File
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plain_parser_returns_empty() {
        let parser = PlainParser;
        let result = parser.parse("some: yaml\nconfig: true", Path::new("config.yaml")).unwrap();
        assert!(result.entities.is_empty());
        assert!(result.imports.is_empty());
        assert!(result.exports.is_empty());
    }

    #[test]
    fn test_plain_parser_file_entity_kind() {
        let parser = PlainParser;
        assert_eq!(parser.file_entity_kind(), EntityKind::File);
    }

    #[test]
    fn test_plain_parser_language_id() {
        let parser = PlainParser;
        assert_eq!(parser.language_id(), "plain");
    }
}
