use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ============================================================
// Enums
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Function,
    Class,
    Module,
    Method,
    Type,
    Test,
    Macro,
    File,
}

impl EntityKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Class => "class",
            Self::Module => "module",
            Self::Method => "method",
            Self::Type => "type",
            Self::Test => "test",
            Self::Macro => "macro",
            Self::File => "file",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "function" => Some(Self::Function),
            "class" => Some(Self::Class),
            "module" => Some(Self::Module),
            "method" => Some(Self::Method),
            "type" => Some(Self::Type),
            "test" => Some(Self::Test),
            "macro" => Some(Self::Macro),
            "file" => Some(Self::File),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityState {
    Defined,
    Specified,
    Implemented,
    Failing,
    Deprecated,
}

impl EntityState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Defined => "DEFINED",
            Self::Specified => "SPECIFIED",
            Self::Implemented => "IMPLEMENTED",
            Self::Failing => "FAILING",
            Self::Deprecated => "DEPRECATED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "DEFINED" => Some(Self::Defined),
            "SPECIFIED" => Some(Self::Specified),
            "IMPLEMENTED" => Some(Self::Implemented),
            "FAILING" => Some(Self::Failing),
            "DEPRECATED" => Some(Self::Deprecated),
            _ => None,
        }
    }

    /// Returns the valid transitions from this state.
    pub fn valid_transitions(&self) -> &'static [EntityState] {
        match self {
            Self::Defined => &[Self::Specified, Self::Implemented, Self::Deprecated],
            Self::Specified => &[Self::Implemented, Self::Failing, Self::Deprecated],
            Self::Implemented => &[Self::Specified, Self::Failing, Self::Deprecated],
            Self::Failing => &[Self::Implemented, Self::Specified, Self::Deprecated],
            Self::Deprecated => &[], // terminal
        }
    }

    pub fn can_transition_to(&self, target: EntityState) -> bool {
        self.valid_transitions().contains(&target)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipType {
    // Entity → Entity
    Calls,
    Implements,
    Extends,
    TestedBy,
    Contains,
    Imports,
    Documents,
    Exports,
    // Entity → Type
    Consumes,
    Produces,
    Throws,
    Defines,
    // Type → Type
    GenericOf,
    TypeParam,
    UnionOf,
    IntersectionOf,
    FieldOf,
}

impl RelationshipType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Calls => "calls",
            Self::Implements => "implements",
            Self::Extends => "extends",
            Self::TestedBy => "tested_by",
            Self::Contains => "contains",
            Self::Imports => "imports",
            Self::Documents => "documents",
            Self::Exports => "exports",
            Self::Consumes => "consumes",
            Self::Produces => "produces",
            Self::Throws => "throws",
            Self::Defines => "defines",
            Self::GenericOf => "generic_of",
            Self::TypeParam => "type_param",
            Self::UnionOf => "union_of",
            Self::IntersectionOf => "intersection_of",
            Self::FieldOf => "field_of",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "calls" => Some(Self::Calls),
            "implements" => Some(Self::Implements),
            "extends" => Some(Self::Extends),
            "tested_by" => Some(Self::TestedBy),
            "contains" => Some(Self::Contains),
            "imports" => Some(Self::Imports),
            "documents" => Some(Self::Documents),
            "exports" => Some(Self::Exports),
            "consumes" => Some(Self::Consumes),
            "produces" => Some(Self::Produces),
            "throws" => Some(Self::Throws),
            "defines" => Some(Self::Defines),
            "generic_of" => Some(Self::GenericOf),
            "type_param" => Some(Self::TypeParam),
            "union_of" => Some(Self::UnionOf),
            "intersection_of" => Some(Self::IntersectionOf),
            "field_of" => Some(Self::FieldOf),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    Primitive,
    Defined,
    Parameterized,
    Structural,
    External,
    Union,
    Intersection,
}

impl TypeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Primitive => "primitive",
            Self::Defined => "defined",
            Self::Parameterized => "parameterized",
            Self::Structural => "structural",
            Self::External => "external",
            Self::Union => "union",
            Self::Intersection => "intersection",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "primitive" => Some(Self::Primitive),
            "defined" => Some(Self::Defined),
            "parameterized" => Some(Self::Parameterized),
            "structural" => Some(Self::Structural),
            "external" => Some(Self::External),
            "union" => Some(Self::Union),
            "intersection" => Some(Self::Intersection),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChainPhase {
    Define,
    Specify,
    Implement,
    Committed,
    Abandoned,
    Blocked,
}

impl ChainPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Define => "DEFINE",
            Self::Specify => "SPECIFY",
            Self::Implement => "IMPLEMENT",
            Self::Committed => "COMMITTED",
            Self::Abandoned => "ABANDONED",
            Self::Blocked => "BLOCKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "DEFINE" => Some(Self::Define),
            "SPECIFY" => Some(Self::Specify),
            "IMPLEMENT" => Some(Self::Implement),
            "COMMITTED" => Some(Self::Committed),
            "ABANDONED" => Some(Self::Abandoned),
            "BLOCKED" => Some(Self::Blocked),
            _ => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Committed | Self::Abandoned)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainType {
    Transaction,
    Propagation,
    Exploration,
}

impl ChainType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Transaction => "transaction",
            Self::Propagation => "propagation",
            Self::Exploration => "exploration",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "transaction" => Some(Self::Transaction),
            "propagation" => Some(Self::Propagation),
            "exploration" => Some(Self::Exploration),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdrType {
    Feature,
    Bugfix,
    Refactor,
    Typo,
    Test,
    Docs,
}

impl AdrType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Feature => "feature",
            Self::Bugfix => "bugfix",
            Self::Refactor => "refactor",
            Self::Typo => "typo",
            Self::Test => "test",
            Self::Docs => "docs",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "feature" => Some(Self::Feature),
            "bugfix" => Some(Self::Bugfix),
            "refactor" => Some(Self::Refactor),
            "typo" => Some(Self::Typo),
            "test" => Some(Self::Test),
            "docs" => Some(Self::Docs),
            _ => None,
        }
    }
}

// ============================================================
// Core domain structs
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub kind: EntityKind,
    pub parent_id: Option<String>,
    pub source: Option<String>,
    pub state: EntityState,
    pub version_ns: Option<String>,
    pub file_path: Option<String>,
    pub intent: Option<String>,
    pub leading_comments: Option<String>,
    pub trailing_comments: Option<String>,
    pub created_at: i64,
    pub modified_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityInput {
    pub name: String,
    pub kind: EntityKind,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub version_ns: Option<String>,
    #[serde(default)]
    pub intent: Option<String>,
}

/// Fields that can be updated on an entity. All Optional — only set fields are applied.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntityUpdate {
    pub name: Option<String>,
    pub kind: Option<EntityKind>,
    pub parent_id: Option<Option<String>>,
    pub source: Option<Option<String>>,
    pub state: Option<EntityState>,
    pub version_ns: Option<Option<String>>,
    pub file_path: Option<Option<String>>,
    pub intent: Option<Option<String>>,
    pub leading_comments: Option<Option<String>>,
    pub trailing_comments: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeNode {
    pub id: String,
    pub kind: TypeKind,
    pub language: Option<String>,
    pub defined_by: Option<String>,
    pub package: Option<String>,
    pub version: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeNodeInput {
    pub id: String,
    pub kind: TypeKind,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub defined_by: Option<String>,
    #[serde(default)]
    pub package: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relationship {
    pub from_id: String,
    pub to_id: String,
    #[serde(rename = "type")]
    pub rel_type: RelationshipType,
    #[serde(default)]
    pub ordinal: i32,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chain {
    pub id: String,
    #[serde(rename = "type")]
    pub chain_type: ChainType,
    pub name: String,
    pub phase: ChainPhase,
    pub author: Option<String>,
    pub adr_id: Option<String>,
    pub started_at: i64,
    pub committed_at: Option<i64>,
    pub base_version: i64,
    pub committed_version: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainInput {
    pub chain_type: ChainType,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Adr {
    pub id: String,
    pub entity_id: String,
    pub chain_id: String,
    pub acceptance_criteria: Vec<String>,
    #[serde(rename = "type")]
    pub adr_type: AdrType,
    pub context: Option<String>,
    pub alternatives: Option<Vec<Alternative>>,
    pub consequences: Option<Vec<String>>,
    pub root_cause: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdrInput {
    pub entity_id: String,
    pub chain_id: String,
    pub adr_type: AdrType,
    pub acceptance_criteria: Vec<String>,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub alternatives: Option<Vec<Alternative>>,
    #[serde(default)]
    pub consequences: Option<Vec<String>>,
    #[serde(default)]
    pub root_cause: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alternative {
    pub option: String,
    pub rejected: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntitySnapshot {
    pub id: String,
    pub entity_id: String,
    pub chain_id: String,
    pub name: String,
    pub kind: EntityKind,
    pub state: EntityState,
    pub source: Option<String>,
    pub file_path: Option<String>,
    pub version_ns: Option<String>,
    pub intent: Option<String>,
    pub snapshot_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSnapshot {
    pub file_path: String,
    pub content: String,
    pub hash: String,
    pub preamble: Option<String>,
    pub state: FileState,
    pub generated: bool,
    pub rendered_at: i64,
    pub materialized_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Missing,
    SnapshotOnly,
    Materialized,
    Drifted,
}

impl FileState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::SnapshotOnly => "snapshot_only",
            Self::Materialized => "materialized",
            Self::Drifted => "drifted",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "missing" => Some(Self::Missing),
            "snapshot_only" => Some(Self::SnapshotOnly),
            "materialized" => Some(Self::Materialized),
            "drifted" => Some(Self::Drifted),
            _ => None,
        }
    }
}

// ============================================================
// Parser output types (used by parser phase, not stored in DB)
// ============================================================

#[derive(Debug, Clone)]
pub struct ParseResult {
    pub entities: Vec<ParsedEntity>,
    pub imports: Vec<ImportInfo>,
    pub exports: Vec<ExportInfo>,
}

#[derive(Debug, Clone)]
pub struct ParsedEntity {
    pub name: String,
    pub kind: EntityKind,
    pub start_line: u32,
    pub end_line: u32,
    pub source: String,
    pub signature: Option<FunctionSignature>,
    pub type_definition: Option<TypeDefinition>,
    pub children: Vec<ParsedEntity>,
    pub implements: Vec<String>,
    pub extends: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct FunctionSignature {
    pub parameters: Vec<ParameterInfo>,
    pub return_type: Option<String>,
    pub is_async: bool,
    pub throws: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ParameterInfo {
    pub name: String,
    pub type_name: String,
    pub optional: bool,
    pub index: u32,
}

#[derive(Debug, Clone)]
pub struct TypeDefinition {
    pub name: String,
    pub kind: String, // "interface" | "type" | "class"
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct ImportInfo {
    pub source: String,
    pub names: Vec<String>,
    pub is_default: bool,
    pub is_namespace: bool,
}

#[derive(Debug, Clone)]
pub struct ExportInfo {
    pub name: String,
    pub is_default: bool,
}

// ============================================================
// Data flow extraction output
// ============================================================

#[derive(Debug, Clone)]
pub struct ExtractionResult {
    pub entities: Vec<ParsedEntity>,
    pub types: Vec<TypeNode>,
    pub relationships: Vec<Relationship>,
}

// ============================================================
// Transaction context
// ============================================================

#[derive(Debug, Clone)]
pub struct TransactionContext {
    pub chain: Chain,
    pub created_entities: Vec<String>,
    pub created_relationships: Vec<RelationshipKey>,
    pub created_adr: Option<String>,
    pub original_entities: HashMap<String, Entity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RelationshipKey {
    pub from_id: String,
    pub to_id: String,
    pub rel_type: RelationshipType,
    pub ordinal: i32,
}
