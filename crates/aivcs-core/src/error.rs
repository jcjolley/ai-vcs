/// Core library errors — every storage/domain function returns these.
#[derive(Debug, thiserror::Error)]
pub enum AivcsError {
    // --- Storage ---
    #[error("entity not found: {0}")]
    EntityNotFound(String),

    #[error("type not found: {0}")]
    TypeNotFound(String),

    #[error("chain not found: {0}")]
    ChainNotFound(String),

    #[error("ADR not found: {0}")]
    AdrNotFound(String),

    #[error("snapshot not found: {0}")]
    SnapshotNotFound(String),

    #[error("duplicate entity name: {0}")]
    DuplicateEntityName(String),

    #[error("duplicate relationship: {from_id} --{rel_type}--> {to_id}")]
    DuplicateRelationship {
        from_id: String,
        to_id: String,
        rel_type: String,
    },

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("postgres error: {0}")]
    PostgresDatabase(String),

    #[error("migration failed at version {version}: {reason}")]
    MigrationFailed { version: u32, reason: String },

    // --- State Machine ---
    #[error("invalid entity state transition: {from} -> {to}")]
    InvalidEntityTransition { from: String, to: String },

    #[error("invalid chain phase transition: {from} -> {to}")]
    InvalidChainTransition { from: String, to: String },

    // --- Validation ---
    #[error("validation failed: {0}")]
    ValidationFailed(String),

    #[error("ADR validation: {errors:?}")]
    AdrValidation { errors: Vec<String> },

    #[error("test_proves coverage incomplete: {uncovered:?} AC items uncovered")]
    TestProvesCoverage { uncovered: Vec<usize> },

    #[error("bugfix ADR requires root_cause")]
    MissingRootCause,

    // --- Parser ---
    #[error("parse error in {language}: {message}")]
    ParseError { language: String, message: String },

    #[error("no entities found in source")]
    NoEntitiesFound,

    // --- Transaction ---
    #[error("chain conflict: entities {conflicting:?} touched by another active chain")]
    ChainConflict { conflicting: Vec<String> },

    #[error("chain is in terminal state: {0}")]
    ChainTerminal(String),

    #[error("chain phase does not allow this operation: {phase} (expected: {expected})")]
    ChainPhaseInvalid { phase: String, expected: String },

    #[error("chain is not an exploration chain: {0}")]
    NotExplorationChain(String),

    #[error("cannot promote chain: {0}")]
    PromotionFailed(String),

    #[error("rollback failed: {0}")]
    RollbackFailed(String),

    #[error("entity already exists: {0}")]
    EntityAlreadyExists(String),

    #[error("delete requires force flag: {0}")]
    DeleteRequiresForce(String),

    // --- Embedding ---
    #[error("embedding generation failed: {0}")]
    EmbeddingError(String),

    #[error("invalid embedding dimension: expected {expected}, got {got}")]
    EmbeddingDimension { expected: usize, got: usize },

    // --- Test Runner ---
    #[error("test runner not available: {0}")]
    TestRunnerUnavailable(String),

    #[error("tests failed: {passed}/{total} passed, {failures:?}")]
    TestsFailed {
        passed: usize,
        total: usize,
        failures: Vec<String>,
    },

    // --- Config ---
    #[error("project not initialized: {0}")]
    NotInitialized(String),

    #[error("invalid config: {0}")]
    InvalidConfig(String),

    // --- IO ---
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, AivcsError>;

impl From<tokio_rusqlite::Error> for AivcsError {
    fn from(err: tokio_rusqlite::Error) -> Self {
        match err {
            tokio_rusqlite::Error::Rusqlite(e) => AivcsError::Database(e),
            tokio_rusqlite::Error::Other(e) => {
                // Try to downcast back to AivcsError (used by conn.call closures)
                match e.downcast::<AivcsError>() {
                    Ok(aivcs_err) => *aivcs_err,
                    Err(other) => AivcsError::PostgresDatabase(other.to_string()),
                }
            }
            tokio_rusqlite::Error::ConnectionClosed => {
                AivcsError::PostgresDatabase("SQLite connection closed".to_string())
            }
            tokio_rusqlite::Error::Close((_, e)) => AivcsError::Database(e),
            _ => AivcsError::PostgresDatabase("unknown async database error".to_string()),
        }
    }
}

/// Convert AivcsError to tokio_rusqlite::Error for use inside conn.call closures.
impl From<AivcsError> for tokio_rusqlite::Error {
    fn from(err: AivcsError) -> Self {
        match err {
            AivcsError::Database(e) => tokio_rusqlite::Error::Rusqlite(e),
            other => tokio_rusqlite::Error::Other(Box::new(other)),
        }
    }
}
