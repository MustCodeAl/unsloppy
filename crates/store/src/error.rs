//! Typed error contract for [`crate::UnsloppyStore`] and [`crate::SyncStore`].

use std::num::{ParseIntError, TryFromIntError};
use std::path::PathBuf;
use std::sync::Arc;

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
    /// Stored schema version metadata could not be parsed as an integer.
    #[error("unreadable store schema version '{stored}': {source}")]
    InvalidSchemaVersion {
        /// Raw metadata string stored under `meta(key = 'version')`.
        stored: String,
        /// Underlying integer parsing error.
        #[source]
        source: ParseIntError,
    },
    /// Database path cannot be represented as valid UTF-8 for Turso.
    #[error("database path is not valid UTF-8: {}", path.display())]
    InvalidPath {
        /// Offending filesystem path.
        path: PathBuf,
    },
    /// Failed to initialize the shared Tokio runtime for [`crate::SyncStore`].
    #[error("failed to initialize sync store runtime: {source}")]
    RuntimeInit {
        /// Shared underlying I/O error raised while constructing the Tokio runtime.
        #[source]
        source: Arc<std::io::Error>,
    },
    /// Background bridge thread for [`crate::SyncStore`] panicked while executing an async operation.
    #[error("sync store bridge thread panicked")]
    BridgePanicked,
    /// Stored SQL integer column was outside the target Rust integer range.
    #[error(
        "corrupt store row at column {column}: integer {value} out of range for {target_type}: {source}"
    )]
    IntRange {
        /// 0-based column index.
        column: usize,
        /// Raw integer stored in SQLite/Turso.
        value: i64,
        /// Target Rust integer type name (`usize`, `u32`, `u64`).
        target_type: &'static str,
        /// Underlying integer conversion error.
        #[source]
        source: TryFromIntError,
    },
    /// Stored column held an unexpected SQL value type or unrecognized enum label.
    #[error("corrupt store row at column {column}: {details}")]
    CorruptRow {
        /// 0-based column index.
        column: usize,
        /// Description of what was expected versus observed.
        details: String,
    },
}
