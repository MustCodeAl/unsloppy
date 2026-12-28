//! Typed configuration discovery, parsing, and validation errors for [`crate::config`].

use std::num::ParseIntError;
use std::path::PathBuf;

pub(crate) const ALLOWED_KEYS: &str = "languages, max_prod_file_lines, max_prod_file_lines_by_lang, max_fn_lines, max_fn_lines_by_lang, max_dir_files, layer_order, crate_order, ts_layer_order, ts_tla_specs, exclude_dirs, disabled_rules, exceptions, wire_dto_types, wire_client_dirs, rust_features, rust_all_features, rust_no_default_features, rust_target, rust_deep_checks, rust_min_coverage_lines, custom_rules";

/// Error returned when discovering, reading, parsing, or validating `unsloppy` configuration.
#[derive(Debug, thiserror::Error)]
#[must_use]
#[non_exhaustive]
pub enum ConfigError {
    /// Reading a discovered configuration file from disk failed.
    #[error(
        "Could not read '{}': {source}. Fix file permissions or check the path.",
        path.display()
    )]
    ReadFile {
        /// Filesystem path of the unreadable configuration file.
        path: PathBuf,
        /// Underlying operating system I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Parsing a `unsloppy.toml` file or `[settings.unsloppy]` section failed.
    #[error("Invalid {source_label}: {source}. Allowed keys: {ALLOWED_KEYS}.")]
    ParseConfigToml {
        /// Human-readable file path or section label.
        source_label: String,
        /// Underlying TOML parser error.
        #[source]
        source: toml::de::Error,
    },
    /// Parsing a `mise.toml`, `.mise.toml`, or `mise.local.toml` file failed.
    #[error("Invalid {source_label}: {source}.")]
    ParseMiseToml {
        /// Human-readable `mise` configuration filename.
        source_label: String,
        /// Underlying TOML parser error.
        #[source]
        source: toml::de::Error,
    },
    /// Parsing a numeric override from `mise` `[env]` or process environment failed.
    #[error(
        "Invalid {source_label} value '{raw}' for UNSLOPPY_{key} ({source}): expected {expected}."
    )]
    InvalidIntOverride {
        /// Configuration source label (`env` or `mise` filename).
        source_label: String,
        /// Environment variable suffix (without `UNSLOPPY_`).
        key: &'static str,
        /// Raw environment or `mise` value that failed to parse.
        raw: String,
        /// Expected range or value description.
        expected: &'static str,
        /// Underlying integer parsing error.
        #[source]
        source: ParseIntError,
    },
    /// A parsed configuration value violated a semantic validation rule.
    #[error("{0}")]
    Validation(String),
}
