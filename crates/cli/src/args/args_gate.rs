//! Arguments and converter for `unsloppy gate` (including `--with` deep Rust tool selection).

use std::path::PathBuf;

use unsloppy_engine::pack::FailFastMode;
use unsloppy_schema::types::StrictMode;
use usage_rs::Args;

use super::args_enums::{GatePhaseArg, LangArg};
use super::args_mcp::{CliOutput, TaintPolicy};
use super::args_types::Command;

/// Output encoding flag for `unsloppy gate` (keeps `GateArgs` <= 3 bools).
#[derive(Debug, Args)]
pub(crate) struct GateOutputArgs {
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy gate`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "read",
    exit_code(0, "all gate steps passed cleanly"),
    exit_code(1, "invalid flags or receipt I/O error"),
    exit_code(
        2,
        "gate failed, degraded under --strict, or tainted under --require-untainted"
    ),
    example(
        "unsloppy gate --phase post-build --strict --receipt",
        help = "Run build gate and write .unsloppy/receipt.json"
    ),
    example(
        "unsloppy gate --phase pre-pr --with audit,geiger,llvm-cov,careful,mutants",
        help = "Run full pre-PR gate with deep Rust security, unsafe, coverage, UB, and mutation checks"
    )
)]
pub(crate) struct GateArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Verification phase.
    #[usage(long, default = "post-build", value_enum)]
    pub(crate) phase: GatePhaseArg,
    /// Fail (exit 2) on warnings or degraded steps when optional tools are missing.
    #[usage(long)]
    pub(crate) strict: bool,
    /// Fail (exit 2) if the resulting receipt is TAINTED.
    #[usage(long)]
    pub(crate) require_untainted: bool,
    /// Stop running later build steps after the first failing step.
    #[usage(long)]
    pub(crate) fail_fast: bool,
    /// Filter language pack.
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangArg>,
    /// Comma-separated step names to skip (always marks receipt TAINTED).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) skip: Vec<String>,
    /// Comma-separated step names to run exclusively (always marks receipt TAINTED).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) only: Vec<String>,
    /// Per-step timeout in seconds (overrides default 600s and `UNSLOPPY_GATE_TIMEOUT_SECS`).
    #[usage(
        long,
        env = "UNSLOPPY_GATE_TIMEOUT_SECS",
        value_hint = ValueHint::Other
    )]
    pub(crate) timeout: Option<u64>,
    /// Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) with: Vec<String>,
    /// Write receipt JSON atomically (defaults to `.unsloppy/receipt.json` when bare `--receipt` is given).
    #[usage(long, default_missing = ".unsloppy/receipt.json", value_hint = ValueHint::FilePath)]
    pub(crate) receipt: Option<String>,
    /// Maximum parallel worker slots (overrides `UNSLOPPY_JOBS`).
    #[usage(short = 'j', long, env = "UNSLOPPY_JOBS", value_hint = ValueHint::Other)]
    pub(crate) jobs: Option<usize>,
    /// Output encoding flag (`--json`).
    #[usage(flatten)]
    pub(crate) out: GateOutputArgs,
}

pub(crate) fn convert_gate(a: GateArgs) -> Command {
    let trim_list = |items: Vec<String>| -> Vec<String> {
        items
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };

    Command::Gate {
        root: a.cwd,
        phase: a.phase.into_phase(),
        strict: if a.strict {
            StrictMode::Strict
        } else {
            StrictMode::Standard
        },
        taint: if a.require_untainted {
            TaintPolicy::Reject
        } else {
            TaintPolicy::Allow
        },
        fail_fast: if a.fail_fast {
            FailFastMode::StopOnFailure
        } else {
            FailFastMode::RunAll
        },
        lang: a.lang.map(LangArg::into_lang),
        skip: trim_list(a.skip),
        only: trim_list(a.only),
        timeout_secs: a.timeout,
        with: trim_list(a.with),
        receipt: a.receipt,
        jobs: a.jobs,
        output: if a.out.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    }
}
