//! Declarative `usage_rs::Config` specification for `unsloppy.toml` and environment variables.

use usage_rs::Config;

/// Repository configuration schema (`unsloppy.toml`).
#[derive(Debug, Config)]
#[expect(
    dead_code,
    reason = "usage-rs Config derive emits config schema metadata for Usage KDL, docs, and manpages while TOML parsing lives in unsloppy-schema"
)]
#[usage(file(path = "unsloppy.toml", findup))]
pub(crate) struct UnsloppySettings {
    /// Enabled language packs (`rust`, `go`, `typescript`, `wire`).
    pub(crate) languages: Option<Vec<String>>,
    /// Default line cap for production source files.
    pub(crate) max_prod_file_lines: Option<u64>,
    /// Default logical line cap for a single production function.
    pub(crate) max_fn_lines: Option<u64>,
    /// Default cap for direct production source files per directory.
    pub(crate) max_dir_files: Option<u64>,
    /// Enforced architectural layer ordering.
    pub(crate) layer_order: Option<Vec<String>>,
    /// Enforced topological crate ordering for `unsloppy dsm`.
    pub(crate) crate_order: Option<Vec<String>>,
    /// Enforced TypeScript module layer ordering.
    pub(crate) ts_layer_order: Option<Vec<String>>,
    /// Workspace-relative paths to TLA+ specs for TypeScript formal checks.
    pub(crate) ts_tla_specs: Option<Vec<String>>,
    /// Directory prefixes excluded from scanning.
    pub(crate) exclude_dirs: Option<Vec<String>>,
    /// Rule IDs disabled across the repository.
    pub(crate) disabled_rules: Option<Vec<String>>,
    /// Cross-language DTO type names checked by the wire contract pack.
    pub(crate) wire_dto_types: Option<Vec<String>>,
    /// Cross-language client directories checked by the wire contract pack.
    pub(crate) wire_client_dirs: Option<Vec<String>>,
    /// Cargo feature names enabled during Rust gate checks.
    pub(crate) rust_features: Option<Vec<String>>,
    /// Enable `--all-features` during Rust gate checks.
    pub(crate) rust_all_features: Option<bool>,
    /// Pass `--no-default-features` during Rust gate checks.
    pub(crate) rust_no_default_features: Option<bool>,
    /// Target triple passed to Cargo during Rust gate checks.
    pub(crate) rust_target: Option<String>,
    /// Deep Rust checks enabled automatically (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
    pub(crate) rust_deep_checks: Option<Vec<String>>,
    /// Minimum required line-coverage percentage when `llvm-cov` runs.
    pub(crate) rust_min_coverage_lines: Option<u64>,
    /// Per-step gate timeout in seconds.
    #[usage(env = "UNSLOPPY_GATE_TIMEOUT_SECS", default = 600)]
    pub(crate) gate_timeout_secs: u64,
    /// Maximum parallel worker slots for `check` and `gate` (`--jobs`).
    #[usage(env = "UNSLOPPY_JOBS")]
    pub(crate) jobs: Option<u64>,
}
