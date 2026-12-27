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

use std::path::{Path, PathBuf};

pub use ai_harness::hooks::{HookInstallReport, HookMode, HookProvider};
pub use ai_harness::sync::{SyncMode, SyncReport};
pub use core_contract::config::{load_repo_config, load_repo_config_with_sources};
pub use core_contract::tools::{TOOL_SPECS, ToolSpec, tool_by_key, tool_for_finding_id};
pub use core_contract::types::{
    Finding, Lang, Layer, OutputFormat, Phase, RepoConfig, RuleException, RuleSpec, Severity,
    Status, StepResult, StrictMode, VerificationReceipt,
};
pub use core_ratchet::waiver::InlineWaiverScope;
pub use core_receipt::batch_script::{
    BatchScriptFalsePositives, BatchScriptFormat, BatchScriptOptions, BatchScriptScope,
    GeneratedBatchScript, generate_batch_script,
};
pub use core_receipt::diff::{ReceiptDiff, diff_receipts};
pub use core_receipt::organize::{FalsePositiveFilter, FindingFilter, GroupBy};
pub use core_receipt::render::render_check_with_options;
pub use core_receipt::render_opts::{RenderOptions, Verbosity};
pub use core_runner::pack::{DoctorCheck, FailFastMode, InitAction, LanguagePack, ProbeLevel};
pub use core_runner::runner::{
    ApplyMode, CheckOptions, CheckReport, GateOptions, GateReport, ScanScope,
};
pub use core_runner::selftest::{SelftestKeepMode, SelftestReport};
pub use core_scanner::dsm::{DsmReport, build_dsm, load_workspace_graph};
pub use pack_rust::crate_context::CrateContextReport;
pub use pack_rust::deps::CargoDepsReport;
pub use pack_rust::timings::TimingsReport;

use pack_go::GoPack;
use pack_rust::RustPack;
use pack_ts::TypeScriptPack;
use pack_wire::WirePack;

static RUST_PACK: RustPack = RustPack;
static GO_PACK: GoPack = GoPack;
static TS_PACK: TypeScriptPack = TypeScriptPack;
static WIRE_PACK: WirePack = WirePack;
static ALL_PACKS: &[&dyn LanguagePack] = &[&RUST_PACK, &GO_PACK, &TS_PACK, &WIRE_PACK];

/// Concrete error returned by programmatic `unsloppy` library calls.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UnsloppyError {
    /// Loading or merging configuration (`unsloppy.toml`, `mise.toml`, local overrides, or env) failed.
    #[error("configuration error: {0}")]
    Config(String),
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
}

/// Builder describing a static D0 check run.
#[derive(Debug, Clone)]
pub struct CheckRequest {
    scope: ScanScope,
    strict: StrictMode,
    lang: Option<Lang>,
    filter: FindingFilter,
    render: RenderOptions,
}

impl Default for CheckRequest {
    fn default() -> Self {
        Self {
            scope: ScanScope::FullRepo,
            strict: StrictMode::Standard,
            lang: None,
            filter: FindingFilter::default(),
            render: RenderOptions::default(),
        }
    }
}

impl CheckRequest {
    /// Scans the full repository with standard severity rules.
    #[must_use]
    pub fn full_repo() -> Self {
        Self::default()
    }

    /// Scans only changed/untracked files in git.
    #[must_use]
    pub fn changed() -> Self {
        Self {
            scope: ScanScope::ChangedOnly,
            ..Self::default()
        }
    }

    /// Treats warnings as failing alongside errors.
    #[must_use]
    pub fn strict(mut self) -> Self {
        self.strict = StrictMode::Strict;
        self
    }

    /// Restricts scanning to a single language pack.
    #[must_use]
    pub fn lang(mut self, lang: Lang) -> Self {
        self.lang = Some(lang);
        self
    }

    /// Applies structured finding filters.
    #[must_use]
    pub fn filter(mut self, filter: FindingFilter) -> Self {
        self.filter = filter;
        self
    }

    /// Configures rendering verbosity, grouping, and output shaping.
    #[must_use]
    pub fn render_options(mut self, render: RenderOptions) -> Self {
        self.render = render;
        self
    }
}

/// Result returned by [`Unsloppy::check`].
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    /// Underlying structured report.
    pub report: CheckReport,
    strict: StrictMode,
    render: RenderOptions,
}

impl CheckOutcome {
    /// Returns `true` when the check passed under the requested strictness policy.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.report.summary.errors == 0
            && (self.strict == StrictMode::Standard || self.report.summary.warnings == 0)
    }

    /// Renders findings in the requested [`OutputFormat`].
    #[must_use]
    pub fn render(&self, format: OutputFormat) -> String {
        render_check_with_options(
            &self.report.findings,
            &self.report.summary,
            format,
            &self.render,
        )
    }

    /// Renders findings as human-readable terminal text.
    #[must_use]
    pub fn render_human(&self) -> String {
        self.render(OutputFormat::Human)
    }

    /// Renders findings in the dedicated zero-ANSI rule-deduplicated agent format (`--agent`).
    #[must_use]
    pub fn render_agent(&self) -> String {
        self.render(OutputFormat::Agent)
    }

    /// Renders findings with full deduplicated verbose diagnostics (`--verbose`).
    #[must_use]
    pub fn render_verbose(&self) -> String {
        let mut opts = self.render.clone();
        opts.verbosity = Verbosity::Verbose;
        render_check_with_options(
            &self.report.findings,
            &self.report.summary,
            OutputFormat::Human,
            &opts,
        )
    }

    /// Generates a runnable, wave-ordered, atomic batch-fix script or swarm prompt from these findings.
    #[must_use]
    pub fn generate_batch_script(&self, options: &BatchScriptOptions) -> GeneratedBatchScript {
        generate_batch_script(&self.report.findings, options)
    }
}

/// Builder describing a staged verification gate run (`pre-commit`, `post-build`, `pre-pr`).
#[derive(Debug, Clone)]
pub struct GateRequest {
    phase: Phase,
    strict: StrictMode,
    fail_fast: FailFastMode,
    lang: Option<Lang>,
    skip: Vec<String>,
    only: Vec<String>,
    with_steps: Vec<String>,
    receipt_path: Option<String>,
    timeout_secs: Option<u64>,
}

impl GateRequest {
    /// Builds a gate request for the specified [`Phase`].
    #[must_use]
    pub fn new(phase: Phase) -> Self {
        Self {
            phase,
            strict: StrictMode::Standard,
            fail_fast: FailFastMode::RunAll,
            lang: None,
            skip: Vec::new(),
            only: Vec::new(),
            with_steps: Vec::new(),
            receipt_path: None,
            timeout_secs: None,
        }
    }

    /// Fast static `pre-commit` gate.
    #[must_use]
    pub fn pre_commit() -> Self {
        Self::new(Phase::PreCommit)
    }

    /// Default `post-build` verification gate (`D0` + `D1`).
    #[must_use]
    pub fn post_build() -> Self {
        Self::new(Phase::PostBuild)
    }

    /// Full `pre-pr` verification gate (`D0` + `D1` + `D2`).
    #[must_use]
    pub fn pre_pr() -> Self {
        Self::new(Phase::PrePr)
    }

    /// Fails on warnings or degraded optional steps.
    #[must_use]
    pub fn strict(mut self) -> Self {
        self.strict = StrictMode::Strict;
        self
    }

    /// Stops running subsequent steps after the first failure.
    #[must_use]
    pub fn fail_fast(mut self) -> Self {
        self.fail_fast = FailFastMode::StopOnFailure;
        self
    }

    /// Restricts execution to one language pack.
    #[must_use]
    pub fn lang(mut self, lang: Lang) -> Self {
        self.lang = Some(lang);
        self
    }

    /// Writes the verification receipt JSON atomically to `path`.
    #[must_use]
    pub fn receipt(mut self, path: impl Into<String>) -> Self {
        self.receipt_path = Some(path.into());
        self
    }

    /// Enables extra deep Rust tools (e.g. `["audit", "geiger", "llvm-cov"]`).
    #[must_use]
    pub fn with_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.with_steps = tools.into_iter().map(Into::into).collect();
        self
    }

    /// Skips named steps (always taints the receipt).
    #[must_use]
    pub fn skip_steps<I, S>(mut self, steps: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.skip = steps.into_iter().map(Into::into).collect();
        self
    }

    /// Runs only named steps (always taints the receipt).
    #[must_use]
    pub fn only_steps<I, S>(mut self, steps: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.only = steps.into_iter().map(Into::into).collect();
        self
    }

    /// Overrides the per-step timeout in seconds.
    #[must_use]
    pub fn timeout_secs(mut self, secs: u64) -> Self {
        self.timeout_secs = Some(secs);
        self
    }
}

/// Primary programmatic client bound to a repository root.
#[derive(Debug, Clone)]
pub struct Unsloppy {
    root: PathBuf,
}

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

    /// Returns every registered deterministic rule specification.
    #[must_use]
    pub fn rules() -> Vec<&'static RuleSpec> {
        let mut all: Vec<&'static RuleSpec> = core_scanner::rules::CORE_RULES.iter().collect();
        for pack in ALL_PACKS {
            all.extend(pack.rules().iter());
        }
        all
    }

    /// Loads layered configuration (`global`, `mise`, `project`, `local`, `env`) and active source labels.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Config`] if any discovered config file is malformed.
    pub fn config(&self) -> Result<(RepoConfig, Vec<String>), UnsloppyError> {
        load_repo_config_with_sources(&self.root).map_err(UnsloppyError::Config)
    }

    /// Probes the local system toolchain, companion integrations, and build-cache conflicts.
    #[must_use]
    pub fn doctor(&self) -> Vec<DoctorCheck> {
        core_runner::runner::run_doctor(&self.root, ALL_PACKS)
    }

    /// Previews or writes starter guardrails, `unsloppy.toml`, and hooks.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Init`] if creating files fails.
    pub fn init(&self, mode: ApplyMode) -> Result<Vec<InitAction>, UnsloppyError> {
        core_runner::runner::run_init(&self.root, mode, ALL_PACKS).map_err(UnsloppyError::Init)
    }

    /// Runs sub-second static D0 checks and companion findings.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Check`] if configuration loading or scanning fails.
    pub fn check(&self, request: CheckRequest) -> Result<CheckOutcome, UnsloppyError> {
        let mut opts = CheckOptions::default_now();
        opts.scope = request.scope;
        opts.lang_filter = request.lang;
        let mut report = core_runner::runner::run_check(&self.root, &opts, ALL_PACKS)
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
        Ok(CheckOutcome {
            report,
            strict: request.strict,
            render: request.render,
        })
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
        if !request.only.is_empty() && opts.skip_steps.is_empty() {
            opts.skip_steps
                .push(format!("--only:{}", request.only.join(",")));
        }
        opts.with_steps = request.with_steps;
        opts.receipt_path = request.receipt_path;
        core_runner::step_exec::set_gate_timeout_override_secs(request.timeout_secs);
        core_runner::step_exec::set_gate_only_steps(request.only);
        let outcome =
            core_runner::runner::run_gate(&self.root, opts, ALL_PACKS).map_err(UnsloppyError::Gate);
        core_runner::step_exec::set_gate_timeout_override_secs(None);
        core_runner::step_exec::set_gate_only_steps(Vec::new());
        let _ = request.strict;
        outcome
    }

    /// Computes the workspace Dependency Structure Matrix (DSM) and upper-triangular violations.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Config`] if configuration loading fails.
    pub fn dsm(&self) -> Result<DsmReport, UnsloppyError> {
        let cfg = load_repo_config(&self.root).map_err(UnsloppyError::Config)?;
        let graph = load_workspace_graph(&self.root);
        Ok(build_dsm(&graph, &cfg.crate_order, &cfg.layer_order))
    }

    /// Audits `Cargo.lock` duplicates, git sources, native TLS, and workspace features.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Deps`] if `Cargo.lock` is missing or unreadable.
    pub fn deps(&self) -> Result<CargoDepsReport, UnsloppyError> {
        pack_rust::deps::analyze_cargo_lock(&self.root).map_err(UnsloppyError::Deps)
    }

    /// Parses `cargo build --timings` HTML reports.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Timings`] if no timing report exists or parsing fails.
    pub fn timings(&self, explicit_file: Option<&Path>) -> Result<TimingsReport, UnsloppyError> {
        pack_rust::timings::analyze_build_timings(&self.root, explicit_file)
            .map_err(UnsloppyError::Timings)
    }

    /// Generates offline crate-context guidance from `Cargo.toml` and `Cargo.lock`.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::CrateContext`] if `Cargo.toml` is missing or malformed.
    pub fn crate_context(&self) -> Result<CrateContextReport, UnsloppyError> {
        pack_rust::crate_context::build_crate_context(&self.root)
            .map_err(UnsloppyError::CrateContext)
    }

    /// Runs live planted-defect self-verification across all rules and receipt diffs.
    #[must_use]
    pub fn selftest(&self, keep: SelftestKeepMode) -> SelftestReport {
        core_runner::selftest::run_selftest(ALL_PACKS, keep)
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
        ai_harness::hooks::install_hooks(&self.root, provider, mode).map_err(UnsloppyError::Hooks)
    }

    /// Syncs or drift-checks canonical `ai/` plugin, skill, and agent files.
    ///
    /// # Errors
    /// Returns [`UnsloppyError::Sync`] if writing generated files fails.
    pub fn sync_harnesses(&self, mode: SyncMode) -> Result<SyncReport, UnsloppyError> {
        ai_harness::sync::sync_harnesses(&self.root, mode).map_err(UnsloppyError::Sync)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programmatic_check_catches_unwrap_and_passes_clean_code() {
        let dir = std::env::temp_dir().join(format!("unsloppy-lib-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn f(x: Option<i32>) -> i32 { x.unwrap() }\n",
        )
        .unwrap();

        let client = Unsloppy::new(&dir);
        let bad = client.check(CheckRequest::full_repo().strict()).unwrap();
        assert!(!bad.is_clean());
        assert!(bad.render_human().contains("RUST_PROD_UNWRAP"));

        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn f(x: Option<i32>) -> i32 { x.unwrap_or(0) }\n",
        )
        .unwrap();
        let good = client.check(CheckRequest::full_repo().strict()).unwrap();
        assert!(good.is_clean());
        assert!(!Unsloppy::rules().is_empty());

        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn f(x: Option<i32>) -> i32 { dbg!(x); x.unwrap() }\n",
        )
        .unwrap();
        let script = client
            .batch_script(
                CheckRequest::full_repo(),
                &BatchScriptOptions::new(BatchScriptFormat::Python),
            )
            .unwrap();
        assert_eq!(script.format, BatchScriptFormat::Python);
        assert!(script.mechanical_groups >= 1);
        assert!(script.content.contains("RUST_DBG_OR_TODO"));
        assert!(script.content.contains("difflib.unified_diff"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
