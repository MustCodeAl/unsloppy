//! Typed error contract for [`crate::UnsloppyStore`] and [`crate::SyncStore`].

use std::path::PathBuf;

use thiserror::Error;

/// Error returned by embedded Turso store operations.
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum StoreError {
    /// Embedded Turso SQL engine error.
    #[error("turso database error: {source}")]
    Turso {
        /// Underlying Turso error.
        #[from]
        source: turso::Error,
    },
    /// Filesystem I/O error creating cache directories or resolving paths.
    #[error("store I/O error: {source}")]
    Io {
        /// Underlying I/O error.
        #[from]
        source: std::io::Error,
    },
    /// JSON serialization or deserialization error for stored payloads.
    #[error("store JSON codec error: {source}")]
    Json {
        /// Underlying `serde_json` error.
        #[from]
        source: serde_json::Error,
    },
    /// Opened database belongs to another schema kind, has incomplete metadata, or uses a newer version.
    #[error("store schema mismatch: {details}")]
    SchemaMismatch {
        /// Human-readable explanation of the mismatch.
        details: String,
    },
    /// Database path cannot be represented as valid UTF-8 for Turso.
    #[error("database path is not valid UTF-8: {}", path.display())]
    InvalidPath {
        /// Offending filesystem path.
        path: PathBuf,
    },
    /// Failed to initialize or bridge the Tokio runtime for [`crate::SyncStore`].
    #[error("failed to initialize sync store runtime: {details}")]
    RuntimeInit {
        /// Human-readable explanation of the runtime initialization failure.
        details: String,
    },
    /// Stored column held an unexpected SQL value type or out-of-range integer.
    #[error("corrupt store row at column {column}: {details}")]
    CorruptRow {
        /// 0-based column index.
        column: usize,
        /// Description of what was expected versus observed.
        details: String,
    },
}
