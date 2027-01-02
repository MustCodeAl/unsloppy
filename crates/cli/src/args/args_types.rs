//! Parsed CLI command AST shared between `usage-rs` argument parsers and dispatch handlers.

use std::path::PathBuf;

use unsloppy_engine::pack::FailFastMode;
use unsloppy_engine::runner::{ApplyMode, ScanScope};
use unsloppy_engine::selftest::SelftestKeepMode;
use unsloppy_harnesses::hooks::{HookMode, HookProvider, HooksBackend};
use unsloppy_harnesses::sync::SyncMode;
use unsloppy_report::batch_script::{
    BatchScriptFalsePositives, BatchScriptFormat, BatchScriptScope,
};
use unsloppy_report::organize::{FindingFilter, GroupBy};
use unsloppy_report::render_opts::{RenderOptions, Verbosity};
use unsloppy_schema::types::{Lang, OutputFormat, Phase, StrictMode};

use super::args_enums::CompletionTarget;
use super::args_manage::InstallMethodArg;
use super::args_mcp::{CliOutput, McpAction, TaintPolicy};

/// Whether `unsloppy ai crate-context` prints only or writes `.unsloppy/crate-context.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CrateContextMode {
    PrintOnly,
    WriteFile,
}

/// Configuration for emitting a runnable batch script from `unsloppy plan --script`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlanScriptConfig {
    pub(crate) format: BatchScriptFormat,
    pub(crate) scope: BatchScriptScope,
    pub(crate) false_positives: BatchScriptFalsePositives,
    pub(crate) rules: Vec<String>,
}

/// Parsed command ready for execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// Print `usage-rs`-rendered top-level or subcommand help.
    Help(String),
    /// Print binary version.
    Version,
    /// Check local tools and configuration conflicts (`unsloppy doctor`).
    Doctor { root: PathBuf, output: CliOutput },
    /// Preview or create starter guardrails (`unsloppy init`).
    Init {
        root: PathBuf,
        apply: ApplyMode,
        output: CliOutput,
    },
    /// Install `unsloppy` binary plus optional hooks and MCP setup (`unsloppy install`).
    Install {
        root: PathBuf,
        method: InstallMethodArg,
        version: Option<String>,
        hooks: bool,
        mcp: bool,
        all: bool,
        dry_run: bool,
        output: CliOutput,
    },
    /// Upgrade `unsloppy` to latest or target release (`unsloppy upgrade`).
    Upgrade {
        root: PathBuf,
        method: InstallMethodArg,
        version: Option<String>,
        check: bool,
        force: bool,
        dry_run: bool,
        output: CliOutput,
    },
    /// Uninstall `unsloppy` and optionally remove MCP registrations (`unsloppy uninstall`).
    Uninstall {
        root: PathBuf,
        method: InstallMethodArg,
        mcp: bool,
        all: bool,
        dry_run: bool,
        output: CliOutput,
    },
    /// Inspect resolved layered configuration (`unsloppy config`).
    Config { root: PathBuf, output: CliOutput },
    /// Run sub-second static D0 checks (`unsloppy check`).
    Check {
        root: PathBuf,
        scope: ScanScope,
        strict: StrictMode,
        lang: Option<Lang>,
        format: OutputFormat,
        out_file: Option<PathBuf>,
        jobs: Option<usize>,
        filter: Box<FindingFilter>,
        render: RenderOptions,
    },
    /// Unified single-shot repo health snapshot (`unsloppy status`).
    Status {
        root: PathBuf,
        format: OutputFormat,
        verbosity: Verbosity,
    },
    /// Prioritized concurrency wave & batch-edit remediation plan (`unsloppy plan`).
    Plan {
        root: PathBuf,
        scope: ScanScope,
        lang: Option<Lang>,
        group_by: GroupBy,
        format: OutputFormat,
        verbosity: Verbosity,
        script: Option<PlanScriptConfig>,
        out_file: Option<PathBuf>,
    },
    /// List deterministic rules (`unsloppy rules list`).
    RulesList {
        lang: Option<Lang>,
        query: Option<String>,
        format: OutputFormat,
    },
    /// Show full specification for one rule (`unsloppy rules show <RULE_ID>`).
    RulesShow { rule_id: String, output: CliOutput },
    /// List project waivers (`unsloppy waivers list`).
    WaiversList { root: PathBuf, output: CliOutput },
    /// Validate zero expired waivers (`unsloppy waivers check`).
    WaiversCheck { root: PathBuf, output: CliOutput },
    /// Run staged verification (`D0` + `D1`) and emit a receipt (`unsloppy gate`).
    Gate {
        root: PathBuf,
        phase: Phase,
        strict: StrictMode,
        taint: TaintPolicy,
        fail_fast: FailFastMode,
        lang: Option<Lang>,
        skip: Vec<String>,
        only: Vec<String>,
        timeout_secs: Option<u64>,
        with: Vec<String>,
        receipt: Option<String>,
        jobs: Option<usize>,
        output: CliOutput,
    },
    /// Read a receipt or diff base vs. head receipts for regressions (`unsloppy inspect`).
    Inspect {
        root: PathBuf,
        receipt: PathBuf,
        diff: Option<(PathBuf, PathBuf)>,
        output: CliOutput,
    },
    /// Record an explicit, justified rule waiver (`unsloppy waive`).
    Waive {
        root: PathBuf,
        rule: String,
        reason: String,
        file: Option<String>,
        expires_on: Option<String>,
        output: CliOutput,
    },
    /// Inspect `Cargo.lock` duplicate crate versions and native TLS crates (`unsloppy deps`).
    Deps { root: PathBuf, output: CliOutput },
    /// Print workspace Dependency Structure Matrix and coupling metrics (`unsloppy dsm`).
    Dsm { root: PathBuf, output: CliOutput },
    /// Parse `cargo build --timings` HTML and highlight slow duplicate crates (`unsloppy timings`).
    Timings {
        root: PathBuf,
        file: Option<PathBuf>,
        output: CliOutput,
    },
    /// Generate or drift-check Antigravity/Claude/Codex/Cursor plugin files (`unsloppy ai sync`).
    AiSync {
        out: PathBuf,
        mode: SyncMode,
        output: CliOutput,
    },
    /// Build a blinded copy-clarity review packet across help, rules, and skills (`unsloppy ai review-copy`).
    AiReviewCopy { output: CliOutput },
    /// Generate offline crate-context guidance from Cargo.toml and Cargo.lock (`unsloppy ai crate-context`).
    AiCrateContext {
        root: PathBuf,
        crate_name: Option<String>,
        mode: CrateContextMode,
        output: CliOutput,
    },
    /// Install, drift-check, or preview verification hooks for AI clients, Git, and `hk` (`unsloppy hooks install` / `unsloppy ai hooks`).
    AiHooks {
        root: PathBuf,
        provider: HookProvider,
        backend: HooksBackend,
        mode: HookMode,
        output: CliOutput,
    },
    /// Run live planted-defect verification across static rules and receipt diffs (`unsloppy selftest`).
    Selftest {
        keep: SelftestKeepMode,
        output: CliOutput,
    },
    /// Run or configure the stdio JSON-RPC 2.0 MCP server (`unsloppy mcp`).
    Mcp(McpAction),
    /// Generate shell completion scripts or Warp/Fig TypeScript specs (`unsloppy completions <shell>`).
    Completions { target: CompletionTarget },
    /// Print the portable Usage KDL CLI specification (`unsloppy spec`).
    Spec,
}
