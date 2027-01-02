//! Ergonomic programmatic library API for embedding `unsloppy` in Rust projects, `xtask` runners,
//! integration tests, and build tooling without spawning the CLI subprocess.
//!
//! ```no_run
//! use unsloppy::{CheckRequest, GateRequest, Unsloppy};
//!
//! let client = Unsloppy::new(".");
//! let check = client.check(CheckRequest::changed().strict())?;
//! if !check.is_clean() {
//!     eprintln!("{}", check.render_human());
//! }
//! let _gate = client.gate(GateRequest::post_build())?;
//! # Ok::<(), unsloppy::UnsloppyError>(())
//! ```

mod error;
mod requests;

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub use error::UnsloppyError;
pub use requests::{CheckOutcome, CheckRequest, GateRequest};
pub use unsloppy_engine::pack::{DoctorCheck, FailFastMode, InitAction, LanguagePack, ProbeLevel};
pub use unsloppy_engine::runner::{
    ApplyMode, CheckOptions, CheckReport, FileGlobFilter, GateOptions, GateReport, ResourceGroup,
    ScanScope, SchedulerTelemetry, StepAccess, StepRecord, StepScheduler,
};
pub use unsloppy_engine::selftest::{SelftestKeepMode, SelftestReport};
pub use unsloppy_harnesses::hooks::{HookInstallReport, HookMode, HookProvider, HooksBackend};
pub use unsloppy_harnesses::sync::{SyncMode, SyncReport};
pub use unsloppy_lang_rust::crate_context::CrateContextReport;
pub use unsloppy_lang_rust::deps::CargoDepsReport;
pub use unsloppy_lang_rust::timings::TimingsReport;
pub use unsloppy_policy::waiver::InlineWaiverScope;
pub use unsloppy_report::batch_script::{
    BatchScriptFalsePositives, BatchScriptFormat, BatchScriptOptions, BatchScriptScope,
    GeneratedBatchScript, generate_batch_script,
};
pub use unsloppy_report::diff::{ReceiptDiff, diff_receipts};
pub use unsloppy_report::organize::{FalsePositiveFilter, FindingFilter, GroupBy};
pub use unsloppy_report::render::render_check_with_options;
pub use unsloppy_report::render_opts::{RenderOptions, Verbosity};
pub use unsloppy_scan::dsm::{DsmReport, build_dsm, load_workspace_graph};
pub use unsloppy_schema::config::{ConfigError, load_repo_config, load_repo_config_with_sources};
pub use unsloppy_schema::tools::{TOOL_SPECS, ToolSpec, tool_by_key, tool_for_finding_id};
pub use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Finding, Lang, Layer, OutputFormat, Phase, RepoConfig,
    RuleException, RuleSpec, Severity, Status, StepResult, StrictMode, VerificationReceipt,
};

use unsloppy_lang_go::GoPack;
use unsloppy_lang_rust::RustPack;
use unsloppy_lang_ts::TypeScriptPack;
use unsloppy_lang_wire::WirePack;

static RUST_PACK: RustPack = RustPack;
static GO_PACK: GoPack = GoPack;
static TS_PACK: TypeScriptPack = TypeScriptPack;
static WIRE_PACK: WirePack = WirePack;
static ALL_PACKS: &[&dyn LanguagePack] = &[&RUST_PACK, &GO_PACK, &TS_PACK, &WIRE_PACK];

static ALL_RULES: LazyLock<Vec<&'static RuleSpec>> = LazyLock::new(|| {
    let mut all: Vec<&'static RuleSpec> = unsloppy_scan::rules::CORE_RULES.iter().collect();
    for pack in ALL_PACKS {
        all.extend(pack.rules().iter());
    }
    all
});

/// Primary programmatic client bound to a repository root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsloppy {
    root: PathBuf,
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Unsloppy>();
    assert_send_sync::<CheckRequest>();
    assert_send_sync::<GateRequest>();
    assert_send_sync::<CheckOutcome>();
    assert_send_sync::<UnsloppyError>();
};

impl Unsloppy {
    /// Creates a client targeting `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Returns the configured repository root path.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns all built-in language packs (`Rust`, `Go`, `TypeScript`, `Wire`).
    #[must_use]
    pub fn packs() -> &'static [&'static dyn LanguagePack] {
        ALL_PACKS
    }

    /// Returns every registered deterministic rule specification from a cached static slice.
    #[must_use]
    pub fn rules() -> &'static [&'static RuleSpec] {
        ALL_RULES.as_slice()
    }

    /// Loads layered configuration (`global`, `mise`, `project`, `local`, `env`) and active source labels.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Config`] if any discovered config file is malformed.
    pub fn config(&self) -> Result<(RepoConfig, Vec<String>), UnsloppyError> {
        Ok(load_repo_config_with_sources(&self.root)?)
    }

    /// Probes the local system toolchain, companion integrations, and build-cache conflicts.
    #[must_use]
    pub fn doctor(&self) -> Vec<DoctorCheck> {
        unsloppy_engine::runner::run_doctor(&self.root, ALL_PACKS)
    }

    /// Previews or writes starter guardrails, `unsloppy.toml`, and hooks.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Init`] if creating files fails.
    pub fn init(&self, mode: ApplyMode) -> Result<Vec<InitAction>, UnsloppyError> {
        unsloppy_engine::runner::run_init(&self.root, mode, ALL_PACKS).map_err(UnsloppyError::Init)
    }

    /// Runs sub-second static D0 checks and companion findings.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Check`] if configuration loading or scanning fails.
    pub fn check(&self, request: CheckRequest) -> Result<CheckOutcome, UnsloppyError> {
        let mut opts = CheckOptions::default_now();
        opts.scope = request.scope;
        opts.lang_filter = request.lang;
        opts.tool_filter.clone_from(&request.filter.tool);
        opts.jobs = request.jobs;
        let mut report = unsloppy_engine::runner::run_check(&self.root, &opts, ALL_PACKS)
            .map_err(UnsloppyError::Check)?;
        if !request.filter.is_empty() {
            report.findings.retain(|f| request.filter.matches(f));
            report.summary.errors = report
                .findings
                .iter()
                .filter(|f| f.severity == Severity::Error)
                .count();
            report.summary.warnings = report.findings.len().saturating_sub(report.summary.errors);
        }
        Ok(CheckOutcome::new(report, request.strict, request.render))
    }

    /// Runs sub-second static D0 checks and builds a runnable, wave-ordered batch-fix script or swarm prompt.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Check`] if configuration loading or scanning fails.
    pub fn batch_script(
        &self,
        request: CheckRequest,
        options: &BatchScriptOptions,
    ) -> Result<GeneratedBatchScript, UnsloppyError> {
        let outcome = self.check(request)?;
        Ok(outcome.generate_batch_script(options))
    }

    /// Runs a staged verification gate (`D0` + `D1` + optional `D2`).
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Gate`] if configuration or receipt persistence fails.
    pub fn gate(&self, request: GateRequest) -> Result<GateReport, UnsloppyError> {
        let mut opts = GateOptions::default_now(request.phase);
        opts.fail_fast = request.fail_fast;
        opts.lang_filter = request.lang;
        opts.skip_steps = request.skip;
        opts.with_steps = request.with_steps;
        opts.receipt_path = request.receipt_path;
        opts.strict = request.strict;
        opts.timeout_secs = request.timeout_secs;
        opts.only_steps = request.only;
        opts.jobs = request.jobs;
        unsloppy_engine::runner::run_gate(&self.root, opts, ALL_PACKS).map_err(UnsloppyError::Gate)
    }

    /// Computes the workspace Dependency Structure Matrix (DSM) and upper-triangular violations.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Config`] if configuration loading fails.
    pub fn dsm(&self) -> Result<DsmReport, UnsloppyError> {
        let cfg = load_repo_config(&self.root)?;
        let graph = load_workspace_graph(&self.root);
        Ok(build_dsm(&graph, &cfg.crate_order, &cfg.layer_order))
    }

    /// Audits `Cargo.lock` duplicates, git sources, native TLS, and workspace features.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Deps`] if `Cargo.lock` is missing or unreadable.
    pub fn deps(&self) -> Result<CargoDepsReport, UnsloppyError> {
        unsloppy_lang_rust::deps::analyze_cargo_lock(&self.root).map_err(UnsloppyError::Deps)
    }

    /// Parses `cargo build --timings` HTML reports.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Timings`] if no timing report exists or parsing fails.
    pub fn timings(&self, explicit_file: Option<&Path>) -> Result<TimingsReport, UnsloppyError> {
        unsloppy_lang_rust::timings::analyze_build_timings(&self.root, explicit_file)
            .map_err(UnsloppyError::Timings)
    }

    /// Generates offline crate-context guidance from `Cargo.toml` and `Cargo.lock`.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::CrateContext`] if `Cargo.toml` is missing or malformed.
    pub fn crate_context(&self) -> Result<CrateContextReport, UnsloppyError> {
        unsloppy_lang_rust::crate_context::build_crate_context(&self.root)
            .map_err(UnsloppyError::CrateContext)
    }

    /// Runs live planted-defect self-verification across all rules and receipt diffs.
    #[must_use]
    pub fn selftest(&self, keep: SelftestKeepMode) -> SelftestReport {
        unsloppy_engine::selftest::run_selftest(ALL_PACKS, keep)
    }

    /// Installs or previews verification hooks for AI clients and git.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Hooks`] if reading or writing hook config fails.
    pub fn hooks(
        &self,
        provider: HookProvider,
        mode: HookMode,
    ) -> Result<HookInstallReport, UnsloppyError> {
        unsloppy_harnesses::hooks::install_hooks(&self.root, provider, mode)
            .map_err(UnsloppyError::Hooks)
    }

    /// Installs, drift-checks, or previews verification hooks with an explicit [`HooksBackend`].
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Hooks`] if reading or writing hook config fails.
    pub fn hooks_with_backend(
        &self,
        provider: HookProvider,
        backend: HooksBackend,
        mode: HookMode,
    ) -> Result<HookInstallReport, UnsloppyError> {
        unsloppy_harnesses::hooks::install_hooks_with_backend(&self.root, provider, backend, mode)
            .map_err(UnsloppyError::Hooks)
    }

    /// Syncs or drift-checks canonical `ai/` plugin, skill, and agent files.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Sync`] if writing generated files fails.
    pub fn sync_harnesses(&self, mode: SyncMode) -> Result<SyncReport, UnsloppyError> {
        unsloppy_harnesses::sync::sync_harnesses(&self.root, mode).map_err(UnsloppyError::Sync)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    #[test]
    fn programmatic_check_catches_unwrap_and_passes_clean_code() {
        let temp_dir = tempfile::tempdir().expect("create temp directory");
        let dir = temp_dir.path();
        std::fs::create_dir_all(dir.join("src")).expect("create test directory");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[lints.clippy]\nunwrap_used = \"warn\"\n",
        )
        .expect("write test fixture file");
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn f(x: Option<i32>) -> i32 { x.unwrap() }\n",
        )
        .expect("write test fixture file");

        let client = Unsloppy::new(dir);
        assert_eq!(CheckRequest::new(), CheckRequest::default());
        let bad = client
            .check(CheckRequest::new().strict())
            .expect("Unsloppy::check should succeed");
        assert!(!bad.is_clean());
        assert!(!bad.findings().is_empty());
        assert_eq!(bad.summary().errors, bad.report().summary.errors);
        assert!(bad.render_human().contains("RUST_PROD_UNWRAP"));
        let owned = bad.into_report();
        assert!(!owned.findings.is_empty());

        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn f(x: Option<i32>) -> i32 { x.unwrap_or(0) }\n",
        )
        .expect("write test fixture file");
        let good = client
            .check(CheckRequest::full_repo().strict())
            .expect("Unsloppy::check should succeed");
        assert!(good.is_clean());
        let first_rules = Unsloppy::rules();
        let second_rules = Unsloppy::rules();
        assert!(!first_rules.is_empty());
        assert!(std::ptr::eq(first_rules, second_rules));

        std::fs::write(
            dir.join("src/lib.rs"),
            "/// Example\n/// ```\n/// let _n: u32 = \"7\".parse().unwrap();\n/// ```\npub fn f(x: Option<i32>) -> i32 { x.unwrap() }\n",
        )
        .expect("write test fixture file");
        let script = client
            .batch_script(
                CheckRequest::full_repo(),
                &BatchScriptOptions::new(BatchScriptFormat::Python),
            )
            .expect("generate batch script");
        assert_eq!(script.format, BatchScriptFormat::Python);
        assert!(script.mechanical_groups >= 1);
        assert!(script.content.contains("RUST_DOC_EXAMPLE_UNWRAP"));
        assert!(script.content.contains("difflib.unified_diff"));

        let io_err = UnsloppyError::io(
            dir.join("missing.toml"),
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing file"),
        );
        assert!(io_err.source().is_some());
        assert!(io_err.to_string().contains("missing.toml"));
    }

    #[test]
    fn gate_request_strict_fails_on_warnings_while_standard_passes() {
        let temp_dir = tempfile::tempdir().expect("create temp directory");
        let dir = temp_dir.path();
        std::fs::create_dir_all(dir.join("src")).expect("create test directory");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[lints.clippy]\nunwrap_used = \"warn\"\n",
        )
        .expect("write test fixture file");
        std::fs::write(
            dir.join("src/lib.rs"),
            "#[derive(Debug)]\npub struct Cfg { pub timeout: u64 }\nimpl Cfg {\n    pub fn get_timeout(&self) -> u64 { self.timeout }\n}\n",
        )
        .expect("write test fixture file");

        let client = Unsloppy::new(dir);
        let standard = client
            .gate(GateRequest::pre_commit())
            .expect("standard pre_commit gate should succeed");
        assert_eq!(standard.check.summary.errors, 0);
        assert!(
            standard.check.summary.warnings > 0,
            "expected warning from RUST_PUBLIC_GET_PREFIX"
        );
        assert_eq!(standard.strict, StrictMode::Standard);
        assert!(standard.passed());
        assert!(standard.is_clean());

        let strict = client
            .gate(GateRequest::pre_commit().strict())
            .expect("strict pre_commit gate should succeed");
        assert_eq!(strict.check.summary.errors, 0);
        assert!(strict.check.summary.warnings > 0);
        assert_eq!(strict.strict, StrictMode::Strict);
        assert!(!strict.passed());
        assert!(!strict.is_clean());
    }
}
