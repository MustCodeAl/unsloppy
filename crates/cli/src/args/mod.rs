//! Typed CLI argument parser powered by `usage-rs` with strict unknown-flag rejection.

mod args_check;
mod args_config;
mod args_enums;
mod args_gate;
mod args_lifecycle;
mod args_manage;
mod args_mcp;
mod args_sub;
mod args_types;

pub(crate) use self::args_manage::InstallMethodArg;
use self::args_manage::{InstallArgs, UninstallArgs, UpgradeArgs};
pub(crate) use self::args_mcp::{
    McpAction, McpClientFilter, McpDryRun, McpProvider, McpScope, McpTokensaveMode,
};

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use unsloppy_engine::runner::{ApplyMode, ScanScope};
use unsloppy_schema::types::{OutputFormat, Phase, StrictMode};
use usage_rs::{Args, Cli, Error as UsageError, Subcommands};

use self::args_check::{CheckFormatGroup, CheckTriageArgs, convert_check_triage};
use self::args_config::UnsloppySettings;
use self::args_enums::{ColorArg, LangArg, OutputFormatArg};
pub(crate) use self::args_enums::{CompletionTarget, McpBridgeTarget};
use self::args_gate::{GateArgs, convert_gate};
use self::args_lifecycle::{
    LifecycleGateArgs, PlanArgs, PreCommitArgs, RulesArgs, StatusArgs, WaiversArgs,
    convert_lifecycle_gate, convert_plan, convert_pre_commit, convert_rules, convert_status,
    convert_waivers,
};
pub(crate) use self::args_mcp::{CliOutput, TaintPolicy};
use self::args_mcp::{McpArgs, convert_mcp_args};
use self::args_sub::{
    AiArgs, CompletionsArgs, HooksArgs, InspectArgs, RootOutputArgs, SelftestArgs, TimingsArgs,
    WaiveArgs, convert_ai, convert_completions, convert_hooks, convert_inspect, convert_selftest,
    convert_waive,
};
pub(crate) use self::args_types::{Command, CrateContextMode, PlanScriptConfig};

/// Root `unsloppy` CLI definition compiled by `usage-rs` (single source of truth for parsing,
/// help text, shell completions, Usage KDL spec, man pages, and Markdown reference).
#[derive(Debug, Cli)]
#[usage(
    bin = "unsloppy",
    version = env!("CARGO_PKG_VERSION"),
    about = "Fast multi-language static verification, architectural layering, and honest receipt engine",
    long_about = "Catches soundness bugs, error-handling gaps, BeautifulRust & API regressions, concurrency hazards, dependency layer violations, hardcoded local paths, Twelve-Factor violations, UI/accessibility/WCAG contrast issues, outdated/vulnerable crates, and incomplete verification before they land in git history. Runs 135 native static D0 checks plus cached external CLI companions (deslop-please, cargo-deslopfy, cargo-audit, cargo-outdated, cargo-nextest, tokensave, anti-slop) under one CLI, Rust library, and rmcp 3.17 server.",
    config = UnsloppySettings,
    unknown_flags = "error",
    args_override_self = false,
    completion
)]
pub(crate) struct UnsloppyCli {
    /// Control terminal ANSI color output (honors NO_COLOR / CLICOLOR / TTY).
    #[usage(long, global, env = "UNSLOPPY_COLOR", value_enum)]
    pub(crate) color: Option<ColorArg>,
    /// Subcommand to execute.
    #[usage(subcommand)]
    pub(crate) command: Option<CliCommand>,
}

/// Top-level `unsloppy` subcommands.
#[derive(Debug, Subcommands)]
pub(crate) enum CliCommand {
    /// Diagnose local toolchains, companions (`deslop-please`, `deslopfy`, `anti-slop`), `tokensave`, and build-cache conflicts.
    #[usage(help_heading = "Setup & diagnostics")]
    Doctor(RootOutputArgs),
    /// Preview or create starter `clippy.toml`, `deny.toml`, `unsloppy.toml`, and hooks.
    #[usage(help_heading = "Setup & diagnostics")]
    Init(InitArgs),
    /// Install, preview, or drift-check verification hooks (`git`, `hk`, `both`, and AI clients).
    #[usage(help_heading = "Setup & diagnostics")]
    Hooks(HooksArgs),
    /// Install `unsloppy` via `mise`, Cargo (system `rustc`), or release archive, plus optional hooks and MCP setup.
    #[usage(help_heading = "Setup & diagnostics")]
    Install(InstallArgs),
    /// Check for updates or upgrade `unsloppy` to the latest release (alias: `update`).
    #[usage(alias = "update", help_heading = "Setup & diagnostics")]
    Upgrade(UpgradeArgs),
    /// Uninstall `unsloppy` and optionally remove user-scope MCP registrations.
    #[usage(help_heading = "Setup & diagnostics")]
    Uninstall(UninstallArgs),
    /// Show the resolved layered configuration (`global < mise < project < local < env`).
    #[usage(help_heading = "Setup & diagnostics")]
    Config(RootOutputArgs),
    /// Run sub-second static D0 checks and companion findings without compiling or invoking AI.
    #[usage(help_heading = "Verification")]
    Check(Box<CheckArgs>),
    /// Lifecycle shortcut: fast D0 pre-commit verification.
    #[usage(name = "pre-commit", help_heading = "Verification")]
    PreCommit(PreCommitArgs),
    /// Lifecycle shortcut: D0 + D1 post-build verification gate.
    #[usage(name = "post-build", help_heading = "Verification")]
    PostBuild(LifecycleGateArgs),
    /// Lifecycle shortcut: full pre-PR gate with receipt generation.
    #[usage(name = "pre-pr", help_heading = "Verification")]
    PrePr(LifecycleGateArgs),
    /// Run staged verification (`D0` + `D1` + `D2`) and record an honest receipt.
    #[usage(help_heading = "Verification")]
    Gate(GateArgs),
    /// Plant broken and clean fixtures to prove rules and receipt diffs catch real defects.
    #[usage(help_heading = "Verification")]
    Selftest(SelftestArgs),
    /// Unified repo health snapshot (doctor, static score, receipt, waivers, AI sync).
    #[usage(help_heading = "Triage & governance")]
    Status(StatusArgs),
    /// Prioritized concurrency wave and batch-edit schedule for parallel agents.
    #[usage(help_heading = "Triage & governance")]
    Plan(PlanArgs),
    /// Search, list, or inspect deterministic rules (`list`, `show <RULE_ID>`).
    #[usage(help_heading = "Triage & governance")]
    Rules(RulesArgs),
    /// List or validate project waivers (`list`, `check`).
    #[usage(help_heading = "Triage & governance")]
    Waivers(WaiversArgs),
    /// Read a receipt or diff base vs. head receipts to block silent regressions.
    #[usage(help_heading = "Triage & governance")]
    Inspect(InspectArgs),
    /// Record an explicit, justified rule waiver in `.unsloppy/waivers.json`.
    #[usage(help_heading = "Triage & governance")]
    Waive(WaiveArgs),
    /// Inspect `Cargo.lock` duplicate versions, git sources, native TLS, and workspace features.
    #[usage(help_heading = "Architecture & build")]
    Deps(RootOutputArgs),
    /// Render workspace Dependency Structure Matrix (DSM) and verify crate layering.
    #[usage(help_heading = "Architecture & build")]
    Dsm(RootOutputArgs),
    /// Parse `cargo build --timings` HTML and highlight slow duplicate crates.
    #[usage(help_heading = "Architecture & build")]
    Timings(TimingsArgs),
    /// Sync multi-agent harnesses, inspect offline crate APIs, build copy-review packets, or install hooks.
    #[usage(help_heading = "Agent & CLI")]
    Ai(AiArgs),
    /// Run the `rmcp 3.17` stdio MCP server or print/check/install client registrations.
    #[usage(help_heading = "Agent & CLI")]
    Mcp(McpArgs),
    /// Generate shell completion scripts via `usage-rs`.
    #[usage(help_heading = "Agent & CLI")]
    Completions(CompletionsArgs),
    /// Emit the portable Usage KDL specification for `unsloppy` (alias: `usage`).
    #[usage(alias = "usage", help_heading = "Agent & CLI")]
    Spec,
}

/// Arguments for `unsloppy init`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "write",
    example(
        "unsloppy init --apply",
        help = "Write starter guardrails and hooks atomically"
    )
)]
pub(crate) struct InitArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Write missing config files and hook scripts atomically.
    #[usage(long, conflicts("--dry-run"))]
    pub(crate) apply: bool,
    /// Preview planned changes without modifying disk (default).
    #[usage(long, conflicts("--apply"))]
    pub(crate) dry_run: bool,
    /// Emit JSON action plan.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy check`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "read",
    exit_code(0, "all static checks passed"),
    exit_code(2, "static errors or strict warnings detected"),
    example(
        "unsloppy check --changed --strict",
        help = "Verify only changed files strictly"
    )
)]
pub(crate) struct CheckArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Scan only files changed/untracked in git (plus manifests).
    #[usage(long)]
    pub(crate) changed: bool,
    /// Treat warnings (not only errors) as a failing exit code (2).
    #[usage(long)]
    pub(crate) strict: bool,
    /// Filter to a specific language pack.
    #[usage(long, value_enum)]
    pub(crate) lang: Option<LangArg>,
    /// Output format (mutually exclusive with shorthand format flags).
    #[usage(long, value_enum)]
    pub(crate) format: Option<OutputFormatArg>,
    /// Shorthand output format switch (`--json`, `--jsonl`, `--md`, `--tsv`, `--compact`, `--sarif`, `--github`).
    #[usage(arg_group)]
    pub(crate) format_flag: Option<CheckFormatGroup>,
    /// Write rendered output atomically to a file (auto-infers format from extension when `--format` is omitted).
    #[usage(short = 'o', long = "out", value_hint = ValueHint::FilePath)]
    pub(crate) out_file: Option<PathBuf>,
    /// Maximum parallel worker slots (overrides `UNSLOPPY_JOBS`).
    #[usage(short = 'j', long, env = "UNSLOPPY_JOBS", value_hint = ValueHint::Other)]
    pub(crate) jobs: Option<usize>,
    /// Grouping, filtering, verbosity, and output-shaping flags.
    #[usage(flatten)]
    pub(crate) triage: CheckTriageArgs,
}

/// Handles `usage-rs` runtime completion (`__complete_word__`) and spec (`__usage_spec__`) endpoints.
#[must_use]
pub(crate) fn handle_runtime_endpoint(argv_with_bin: &[OsString]) -> Option<String> {
    let args_after_bin: Vec<&OsStr> = argv_with_bin
        .iter()
        .skip(1)
        .map(OsString::as_os_str)
        .collect();
    let completion_args = argv_with_bin.get(1..).unwrap_or(&[]);
    UnsloppyCli::spec_request(&args_after_bin)
        .or_else(|| UnsloppyCli::completion_request(completion_args))
}

/// Emits the portable Usage KDL CLI specification generated by `usage-rs`.
#[must_use]
pub(crate) fn usage_spec_kdl() -> String {
    UnsloppyCli::to_kdl()
}

/// Error returned when rendering an MCP bridge artifact via `usage-mcp-bridge`.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CompletionRenderError {
    /// Generating MCP tool descriptors or server code from the CLI spec failed.
    #[error(transparent)]
    Bridge(#[from] usage_mcp_bridge::BridgeError),
    /// Serializing the MCP tool descriptor catalog to JSON failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// Generates a shell completion script, IDE-style completion spec (`usage-ide-completions`),
/// or MCP schema / SDK module (`usage-mcp-bridge`) for `target`.
///
/// # Errors
/// Returns [`CompletionRenderError`] if `usage-mcp-bridge` detects duplicate tool names or
/// JSON serialization fails.
pub(crate) fn completion_script(target: CompletionTarget) -> Result<String, CompletionRenderError> {
    match target {
        CompletionTarget::Shell(shell) => Ok(UnsloppyCli::completion_script(shell)),
        CompletionTarget::Ide(ide_target) => Ok(usage_ide_completions::render(
            UnsloppyCli::spec(),
            ide_target,
        )),
        CompletionTarget::McpBridge(bridge_target) => {
            let spec = UnsloppyCli::spec();
            let mcp_opts = usage_mcp_bridge::McpOptions::new()
                .with_naming(usage_mcp_bridge::ToolNaming::BinPrefixed);
            match bridge_target {
                McpBridgeTarget::Schema => {
                    let tools = usage_mcp_bridge::tool_descriptors_from_spec(spec, &mcp_opts)?;
                    Ok(serde_json::to_string_pretty(&tools)?)
                }
                McpBridgeTarget::Rmcp => {
                    let codegen =
                        usage_mcp_bridge::CodegenOptions::new().with_mcp_options(mcp_opts);
                    Ok(usage_mcp_bridge::generate_rmcp_module(spec, &codegen)?)
                }
                McpBridgeTarget::RustSdk => {
                    let codegen =
                        usage_mcp_bridge::CodegenOptions::new().with_mcp_options(mcp_opts);
                    Ok(usage_mcp_bridge::generate_rust_mcp_sdk_module(
                        spec, &codegen,
                    )?)
                }
            }
        }
    }
}

/// Dynamically renders help pages for the root command and every visible subcommand directly from
/// `UnsloppyCli` metadata (zero hardcoded help text).
#[must_use]
pub(crate) fn all_help_pages() -> Vec<(String, String)> {
    let root = UnsloppyCli::command();
    let mut pages = Vec::new();
    if let Some(root_help) = UnsloppyCli::render_help(root, true) {
        pages.push(("root".to_string(), root_help));
    }
    for sub in root.subcommands {
        if let Some(rendered) = UnsloppyCli::render_help(sub, true) {
            pages.push((sub.name.to_string(), rendered));
        }
    }
    pages
}

/// Parses raw CLI arguments (excluding `argv[0]`) into `Command` via `usage-rs`.
///
/// # Errors
/// Rejects missing arguments, conflicting flags, or unknown flags with `usage-rs` diagnostics.
pub(crate) fn parse_args(args: &[String]) -> Result<Command, String> {
    if args.is_empty() {
        return Ok(Command::Help(
            UnsloppyCli::render_help(UnsloppyCli::command(), false).unwrap_or_default(),
        ));
    }

    let os_refs: Vec<&OsStr> = args.iter().map(|s| OsStr::new(s.as_str())).collect();
    let parsed = match UnsloppyCli::parse_from(&os_refs) {
        Ok(cli) => cli,
        Err(UsageError::Help { cmd, long }) => {
            return Ok(Command::Help(
                UnsloppyCli::render_help(cmd, long).unwrap_or_default(),
            ));
        }
        Err(UsageError::Version { .. }) => {
            return Ok(Command::Version);
        }
        Err(err) => {
            return Err(format!(
                "{}\nRun `unsloppy --help` to see usage.",
                UnsloppyCli::render_failure(&os_refs, &err)
            ));
        }
    };

    if let Some(color) = parsed.color {
        unsloppy_sys::set_color_choice(color.into_choice());
    }

    let Some(sub) = parsed.command else {
        return Ok(Command::Help(
            UnsloppyCli::render_help(UnsloppyCli::command(), false).unwrap_or_default(),
        ));
    };

    convert_command(sub)
}

fn convert_command(sub: CliCommand) -> Result<Command, String> {
    match sub {
        CliCommand::Doctor(a) => Ok(Command::Doctor {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Init(a) => Ok(Command::Init {
            root: a.cwd,
            apply: if a.apply && !a.dry_run {
                ApplyMode::Apply
            } else {
                ApplyMode::DryRun
            },
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Hooks(a) => Ok(convert_hooks(a)),
        CliCommand::Install(a) => Ok(Command::Install {
            root: a.cwd,
            method: a.method,
            version: a.version,
            hooks: a.hooks,
            mcp: a.mcp,
            all: a.all,
            dry_run: a.out.dry_run,
            output: if a.out.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Upgrade(a) => Ok(Command::Upgrade {
            root: a.cwd,
            method: a.method,
            version: a.version,
            check: a.check,
            force: a.force,
            dry_run: a.out.dry_run,
            output: if a.out.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Uninstall(a) => Ok(Command::Uninstall {
            root: a.cwd,
            method: a.method,
            mcp: a.mcp,
            all: a.all,
            dry_run: a.out.dry_run,
            output: if a.out.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Config(a) => Ok(Command::Config {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Check(a) => convert_check(*a),
        CliCommand::PreCommit(a) => Ok(convert_pre_commit(a)),
        CliCommand::PostBuild(a) => Ok(convert_lifecycle_gate(a, Phase::PostBuild)),
        CliCommand::PrePr(a) => Ok(convert_lifecycle_gate(a, Phase::PrePr)),
        CliCommand::Status(a) => Ok(convert_status(a)),
        CliCommand::Plan(a) => Ok(convert_plan(a)),
        CliCommand::Rules(a) => Ok(convert_rules(a)),
        CliCommand::Waivers(a) => Ok(convert_waivers(a)),
        CliCommand::Gate(a) => Ok(convert_gate(a)),
        CliCommand::Inspect(a) => convert_inspect(a),
        CliCommand::Waive(a) => Ok(convert_waive(a)),
        CliCommand::Deps(a) => Ok(Command::Deps {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Dsm(a) => Ok(Command::Dsm {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Timings(a) => Ok(Command::Timings {
            root: a.cwd,
            file: a.file,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Ai(a) => Ok(convert_ai(a)),
        CliCommand::Selftest(a) => Ok(convert_selftest(&a)),
        CliCommand::Mcp(a) => Ok(Command::Mcp(convert_mcp_args(a))),
        CliCommand::Completions(a) => Ok(convert_completions(&a)),
        CliCommand::Spec => Ok(Command::Spec),
    }
}

fn convert_check(a: CheckArgs) -> Result<Command, String> {
    if a.format.is_some() && a.format_flag.is_some() {
        return Err(
            "Pass either `--format <FORMAT>` or a shorthand flag (`--json`, `--jsonl`, `--md`, `--tsv`, `--compact`, `--sarif`, `--github`), not both."
                .to_string(),
        );
    }
    let format = if let Some(fmt) = a.format {
        fmt.into_format()
    } else if let Some(flag) = a.format_flag {
        flag.into_format()
    } else if let Some(ext) = a
        .out_file
        .as_deref()
        .and_then(|p| p.extension())
        .and_then(OsStr::to_str)
    {
        unsloppy_report::render_opts::parse_output_format(ext).unwrap_or(OutputFormat::Human)
    } else {
        OutputFormat::Human
    };

    let (filter, render) = convert_check_triage(a.triage);
    Ok(Command::Check {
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
        out_file: a.out_file,
        jobs: a.jobs,
        filter: Box::new(filter),
        render,
    })
}

#[cfg(test)]
mod usage_tests;
