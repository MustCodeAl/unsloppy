//! Lifecycle shortcut commands (`pre-commit`, `post-build`, `pre-pr`, `status`, `plan`, `rules`, `waivers`).

use std::path::PathBuf;

use unsloppy_engine::pack::FailFastMode;
use unsloppy_engine::runner::ScanScope;
use unsloppy_report::batch_script::{BatchScriptFalsePositives, BatchScriptScope};
use unsloppy_report::organize::GroupBy;
use unsloppy_report::render_opts::Verbosity;
use unsloppy_schema::types::{OutputFormat, Phase, StrictMode};
use usage_rs::{Args, Subcommands};

use super::args_enums::{
    BatchScriptFormatArg, BatchScriptScopeArg, GroupByArg, LangArg, LangFilterArg, OutputFormatArg,
};
use super::args_mcp::{CliOutput, TaintPolicy};
use super::args_types::{Command, PlanScriptConfig};

/// Shared quiet/verbose output-detail flags (keeps structs <= 3 bools).
#[derive(Debug, Args)]
pub(crate) struct VerbosityFlags {
    /// Short/quiet 1-line output.
    #[usage(short = 'q', long, alias = "short", conflicts("--verbose"))]
    pub(crate) quiet: bool,
    /// Verbose diagnostic output.
    #[usage(short = 'v', long, conflicts("--quiet"))]
    pub(crate) verbose: bool,
}

impl VerbosityFlags {
    pub(crate) const fn into_verbosity(self) -> Verbosity {
        if self.quiet {
            Verbosity::Quiet
        } else if self.verbose {
            Verbosity::Verbose
        } else {
            Verbosity::Normal
        }
    }
}

/// Shared output flag for lifecycle gates (keeps `LifecycleGateArgs` <= 3 bools).
#[derive(Debug, Args)]
pub(crate) struct LifecycleJsonFlag {
    /// Emit structured JSON receipt.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy pre-commit`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "read",
    example(
        "unsloppy pre-commit --changed --strict",
        help = "Fast D0 static check before committing"
    )
)]
pub(crate) struct PreCommitArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Scan only uncommitted/untracked files.
    #[usage(long)]
    pub(crate) changed: bool,
    /// Fail on warnings as well as errors.
    #[usage(long)]
    pub(crate) strict: bool,
    /// Language filter.
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangArg>,
    /// Rendered report encoding (`human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`).
    #[usage(long, value_enum, conflicts("--json"))]
    pub(crate) format: Option<OutputFormatArg>,
    /// Shorthand for `--format json`.
    #[usage(long, conflicts("--format"))]
    pub(crate) json: bool,
    /// Maximum parallel worker slots (overrides `UNSLOPPY_JOBS`).
    #[usage(short = 'j', long, env = "UNSLOPPY_JOBS", value_hint = ValueHint::Other)]
    pub(crate) jobs: Option<usize>,
    /// Verbosity flags (`-q`/`--quiet`, `-v`/`--verbose`).
    #[usage(flatten)]
    pub(crate) detail: VerbosityFlags,
}

/// Arguments for `unsloppy post-build` and `unsloppy pre-pr`.
#[derive(Debug, Args)]
#[usage(args_override_self = false, effect = "read")]
pub(crate) struct LifecycleGateArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Treat warnings or degraded optional steps as failure.
    #[usage(long)]
    pub(crate) strict: bool,
    /// Fail if the resulting receipt is TAINTED.
    #[usage(long)]
    pub(crate) fail_on_taint: bool,
    /// Stop at the first failing verification step.
    #[usage(long)]
    pub(crate) fail_fast: bool,
    /// Language filter.
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangArg>,
    /// Comma-separated step names to skip (marks receipt TAINTED).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) skip: Vec<String>,
    /// Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) with: Vec<String>,
    /// Receipt output path (defaults to `.unsloppy/receipt.json` on `pre-pr`).
    #[usage(long, value_hint = ValueHint::FilePath)]
    pub(crate) receipt: Option<String>,
    /// Maximum parallel worker slots (overrides `UNSLOPPY_JOBS`).
    #[usage(short = 'j', long, env = "UNSLOPPY_JOBS", value_hint = ValueHint::Other)]
    pub(crate) jobs: Option<usize>,
    /// Output encoding flag (`--json`).
    #[usage(flatten)]
    pub(crate) out: LifecycleJsonFlag,
}

/// Arguments for `unsloppy status`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "read",
    example(
        "unsloppy status --json",
        help = "Unified doctor + check + receipt + waivers + sync snapshot"
    )
)]
pub(crate) struct StatusArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit structured JSON status snapshot.
    #[usage(long, conflicts("--md"))]
    pub(crate) json: bool,
    /// Emit GitHub-flavored Markdown status summary.
    #[usage(long, conflicts("--json"))]
    pub(crate) md: bool,
    /// Verbosity flags (`-q`/`--quiet`, `-v`/`--verbose`).
    #[usage(flatten)]
    pub(crate) detail: VerbosityFlags,
}

/// Batch script generation options flattened into `unsloppy plan`.
#[derive(Debug, Args)]
pub(crate) struct PlanScriptArgs {
    /// Emit a runnable batch-fix script (`python`, `node`, `shell`) or swarm `prompt`.
    #[usage(long, value_enum)]
    pub(crate) script: Option<BatchScriptFormatArg>,
    /// Limit generated script to `all`, `mechanical-only`, or `blockers-only`.
    #[usage(long, value_enum)]
    pub(crate) script_scope: Option<BatchScriptScopeArg>,
    /// Restrict generated script to specific rule IDs (comma-separated or repeatable).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) rule: Vec<String>,
    /// Include findings flagged as likely false positives in generated scripts.
    #[usage(long)]
    pub(crate) include_fp: bool,
    /// Write plan or generated batch script atomically to a file.
    #[usage(short = 'o', long = "out", value_hint = ValueHint::FilePath)]
    pub(crate) out_file: Option<PathBuf>,
}

/// Arguments for `unsloppy plan`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "read",
    example(
        "unsloppy plan --json",
        help = "Emit prioritized concurrency waves and batch-edit schedule"
    ),
    example(
        "unsloppy plan --script python -o unsloppy_batch_fix.py",
        help = "Generate a wave-ordered dry-run/apply Python batch-fix script"
    )
)]
pub(crate) struct PlanArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Plan only for changed/untracked files.
    #[usage(long)]
    pub(crate) changed: bool,
    /// Language filter.
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangArg>,
    /// Grouping dimension for organized buckets.
    #[usage(long, value_enum)]
    pub(crate) group_by: Option<GroupByArg>,
    /// Emit structured JSON plan (`concurrency_plan`, `batch_hints`, `facets`, `organized`).
    #[usage(long, conflicts("--md"))]
    pub(crate) json: bool,
    /// Emit Markdown plan.
    #[usage(long, conflicts("--json"))]
    pub(crate) md: bool,
    /// Verbosity flags (`-q`/`--quiet`, `-v`/`--verbose`).
    #[usage(flatten)]
    pub(crate) detail: VerbosityFlags,
    /// Batch script generation and file output options.
    #[usage(flatten)]
    pub(crate) script_opts: PlanScriptArgs,
}

/// Arguments for `unsloppy rules`.
#[derive(Debug, Args)]
#[usage(args_override_self = false, effect = "read")]
pub(crate) struct RulesArgs {
    /// Subcommand (`list` or `show`). Defaults to `list` when omitted.
    #[usage(subcommand)]
    pub(crate) action: Option<RulesSubcommand>,
    /// Language filter when listing rules directly (`unsloppy rules --lang rust`).
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangFilterArg>,
    /// Case-insensitive keyword filter.
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) query: Option<String>,
    /// Emit JSON catalog.
    #[usage(long, conflicts("--md"))]
    pub(crate) json: bool,
    /// Emit Markdown table.
    #[usage(long, conflicts("--json"))]
    pub(crate) md: bool,
}

/// Subcommands under `unsloppy rules`.
#[derive(Debug, Subcommands)]
pub(crate) enum RulesSubcommand {
    /// List deterministic rules (filterable by `--lang` and `--query`).
    List(RulesListArgs),
    /// Show complete details, rationale, and fix for one rule ID.
    Show(RulesShowArgs),
}

/// Arguments for `unsloppy rules list`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct RulesListArgs {
    /// Language filter.
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangFilterArg>,
    /// Case-insensitive keyword filter.
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) query: Option<String>,
    /// Emit JSON catalog.
    #[usage(long, conflicts("--md"))]
    pub(crate) json: bool,
    /// Emit Markdown table.
    #[usage(long, conflicts("--json"))]
    pub(crate) md: bool,
}

/// Arguments for `unsloppy rules show <RULE_ID>`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct RulesShowArgs {
    /// Exact rule ID (case-insensitive).
    #[usage(value_hint = ValueHint::Other)]
    pub(crate) rule_id: String,
    /// Emit JSON rule record.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy waivers`.
#[derive(Debug, Args)]
#[usage(args_override_self = false, effect = "read")]
pub(crate) struct WaiversArgs {
    /// Subcommand (`list` or `check`). Defaults to `list` when omitted.
    #[usage(subcommand)]
    pub(crate) action: Option<WaiversSubcommand>,
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit structured JSON.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Subcommands under `unsloppy waivers`.
#[derive(Debug, Subcommands)]
pub(crate) enum WaiversSubcommand {
    /// List active, expired, and stale waivers from `.unsloppy/waivers.json`.
    List(WaiversLeafArgs),
    /// Verify zero expired or stale waivers (exits 2 if any exist).
    Check(WaiversLeafArgs),
}

/// Shared leaf arguments for `unsloppy waivers list|check`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct WaiversLeafArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit structured JSON.
    #[usage(long)]
    pub(crate) json: bool,
}

pub(crate) fn convert_pre_commit(a: PreCommitArgs) -> Command {
    let format = if let Some(fmt) = a.format {
        fmt.into_format()
    } else if a.json {
        OutputFormat::Json
    } else {
        OutputFormat::Human
    };
    Command::Check {
        root: a.cwd,
        scope: if a.changed {
            ScanScope::ChangedOnly
        } else {
            ScanScope::FullRepo
        },
        strict: if a.strict {
            StrictMode::Strict
        } else {
            StrictMode::Standard
        },
        lang: a.lang.map(LangArg::into_lang),
        format,
        out_file: None,
        jobs: a.jobs,
        filter: Box::default(),
        render: unsloppy_report::render_opts::RenderOptions {
            verbosity: a.detail.into_verbosity(),
            ..unsloppy_report::render_opts::RenderOptions::default()
        },
    }
}

pub(crate) fn convert_lifecycle_gate(a: LifecycleGateArgs, phase: Phase) -> Command {
    let receipt = a.receipt.or_else(|| {
        if phase == Phase::PrePr {
            Some(".unsloppy/receipt.json".to_string())
        } else {
            None
        }
    });
    Command::Gate {
        root: a.cwd,
        phase,
        strict: if a.strict {
            StrictMode::Strict
        } else {
            StrictMode::Standard
        },
        taint: if a.fail_on_taint {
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
        skip: a.skip,
        only: Vec::new(),
        timeout_secs: None,
        with: a.with,
        receipt,
        jobs: a.jobs,
        output: if a.out.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    }
}

pub(crate) fn convert_status(a: StatusArgs) -> Command {
    let format = if a.json {
        OutputFormat::Json
    } else if a.md {
        OutputFormat::Markdown
    } else {
        OutputFormat::Human
    };
    Command::Status {
        root: a.cwd,
        format,
        verbosity: a.detail.into_verbosity(),
    }
}

pub(crate) fn convert_plan(a: PlanArgs) -> Command {
    let format = if a.json {
        OutputFormat::Json
    } else if a.md {
        OutputFormat::Markdown
    } else {
        OutputFormat::Human
    };
    let script = a.script_opts.script.map(|script_fmt| PlanScriptConfig {
        format: script_fmt.into_format(),
        scope: a
            .script_opts
            .script_scope
            .map_or(BatchScriptScope::All, BatchScriptScopeArg::into_scope),
        false_positives: if a.script_opts.include_fp {
            BatchScriptFalsePositives::Include
        } else {
            BatchScriptFalsePositives::Exclude
        },
        rules: a.script_opts.rule,
    });
    Command::Plan {
        root: a.cwd,
        scope: if a.changed {
            ScanScope::ChangedOnly
        } else {
            ScanScope::FullRepo
        },
        lang: a.lang.map(LangArg::into_lang),
        group_by: a.group_by.map_or(GroupBy::File, GroupByArg::into_group_by),
        format,
        verbosity: a.detail.into_verbosity(),
        script,
        out_file: a.script_opts.out_file,
    }
}

pub(crate) fn convert_rules(a: RulesArgs) -> Command {
    match a.action {
        Some(RulesSubcommand::Show(s)) => Command::RulesShow {
            rule_id: s.rule_id,
            output: if s.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        Some(RulesSubcommand::List(l)) => Command::RulesList {
            lang: l.lang.map(LangFilterArg::into_lang),
            query: l.query,
            format: if l.json {
                OutputFormat::Json
            } else if l.md {
                OutputFormat::Markdown
            } else {
                OutputFormat::Human
            },
        },
        None => Command::RulesList {
            lang: a.lang.map(LangFilterArg::into_lang),
            query: a.query,
            format: if a.json {
                OutputFormat::Json
            } else if a.md {
                OutputFormat::Markdown
            } else {
                OutputFormat::Human
            },
        },
    }
}

pub(crate) fn convert_waivers(a: WaiversArgs) -> Command {
    match a.action {
        Some(WaiversSubcommand::Check(c)) => Command::WaiversCheck {
            root: c.cwd,
            output: if c.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        Some(WaiversSubcommand::List(l)) => Command::WaiversList {
            root: l.cwd,
            output: if l.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        None => Command::WaiversList {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
    }
}
