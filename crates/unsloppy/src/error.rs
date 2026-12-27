//! Error types returned by programmatic [`crate::Unsloppy`] calls.

use std::path::PathBuf;

use unsloppy_schema::config::ConfigError;

/// Concrete error returned by programmatic `unsloppy` library calls.
#[derive(Debug, thiserror::Error)]
#[must_use]
#[non_exhaustive]
pub enum UnsloppyError {
    /// Loading or merging configuration (`unsloppy.toml`, `mise.toml`, local overrides, or env) failed.
    #[error("configuration error: {0}")]
    Config(#[from] ConfigError),
    /// Running static D0 checks failed.
    #[error("static check failed: {0}")]
    Check(String),
    /// Running a verification gate failed.
    #[error("verification gate failed: {0}")]
    Gate(String),
    /// Running `init` failed.
    #[error("init failed: {0}")]
    Init(String),
    /// Dependency audit (`Cargo.lock`) failed.
    #[error("dependency audit failed: {0}")]
    Deps(String),
    /// Build timings analysis failed.
    #[error("timings analysis failed: {0}")]
    Timings(String),
    /// Generating crate context failed.
    #[error("crate context failed: {0}")]
    CrateContext(String),
    /// Installing or checking hooks failed.
    #[error("hooks error: {0}")]
    Hooks(String),
    /// Syncing or drift-checking AI harness files failed.
    #[error("ai sync error: {0}")]
    Sync(String),
    /// Reading or writing a filesystem path failed.
    #[error("I/O error at '{}': {source}", path.display())]
    Io {
        /// Filesystem path associated with the failed operation.
        path: PathBuf,
        /// Underlying operating system I/O error.
        #[source]
        source: std::io::Error,
    },
}

impl UnsloppyError {
    /// Constructs a structured [`UnsloppyError::Io`] preserving the path and underlying error source.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
