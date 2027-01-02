//! `usage-rs` argument structs and validators for `inspect`, `waive`, `deps`, `dsm`, `timings`, `ai`, `selftest`, and `completions`.

use std::path::PathBuf;

use unsloppy_engine::selftest::SelftestKeepMode;
use unsloppy_harnesses::hooks::HookMode;
use unsloppy_harnesses::sync::SyncMode;
use usage_rs::{Args, Subcommands};

use super::args_enums::{HookProviderArg, HooksBackendArg, ShellArg};
use super::args_mcp::CliOutput;
use super::args_types::{Command, CrateContextMode};

/// Shared `--cwd` and `--json` flags.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct RootOutputArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit machine-readable JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy inspect`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    example(
        "unsloppy inspect --diff base.json .unsloppy/receipt.json",
        help = "Block silent regressions between two verification receipts"
    )
)]
pub(crate) struct InspectArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Compare `<base-receipt.json>` vs. `<head-receipt.json>` and fail on regressions.
    #[usage(long)]
    pub(crate) diff: bool,
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
    /// Receipt path (or `<base> <head>` when `--diff` is set).
    #[usage(value_hint = ValueHint::FilePath)]
    pub(crate) paths: Vec<PathBuf>,
}

/// Arguments for `unsloppy waive`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "write",
    example(
        "unsloppy waive RUST_CLONE_DENSITY --reason \"Verified non-empty invariant above\"",
        help = "Record a justified exception in .unsloppy/waivers.json"
    )
)]
pub(crate) struct WaiveArgs {
    /// Rule ID to waive (for example `RUST_CLONE_DENSITY`).
    #[usage(value_hint = ValueHint::Other)]
    pub(crate) rule: String,
    /// Technical justification explaining why this exception is safe (>= 12 chars).
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) reason: String,
    /// Limit waiver to a single workspace-relative POSIX file path.
    #[usage(long, value_hint = ValueHint::FilePath)]
    pub(crate) file: Option<String>,
    /// Expiration date (`YYYY-MM-DD`) after which `CORE_EXPIRED_WAIVER` fails.
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) expires: Option<String>,
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit JSON record.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy timings`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct TimingsArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Explicit path to `cargo-timing*.html`.
    #[usage(long, value_hint = ValueHint::FilePath)]
    pub(crate) file: Option<PathBuf>,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy ai`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct AiArgs {
    /// AI harness subcommand (`sync`, `review-copy`, `crate-context`, or `hooks`).
    #[usage(subcommand)]
    pub(crate) action: AiSubcommand,
}

/// Subcommands under `unsloppy ai`.
#[derive(Debug, Subcommands)]
pub(crate) enum AiSubcommand {
    /// Generate or drift-check Antigravity, Claude Code, Codex, and Cursor plugin files.
    Sync(AiSyncArgs),
    /// Build a blinded copy-clarity review packet across help, rules, principles, and skills.
    ReviewCopy(AiReviewCopyArgs),
    /// Generate offline crate-context guidance or inspect a cached crate's `pub` API.
    CrateContext(AiCrateContextArgs),
    /// Install or preview verification hooks for Claude Code, Codex, Cursor, Antigravity, or Git.
    Hooks(AiHooksArgs),
}

/// Arguments for `unsloppy ai sync`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct AiSyncArgs {
    /// Output repository directory (default: current directory `.`).
    #[usage(long, value_hint = ValueHint::DirPath)]
    pub(crate) out: Option<PathBuf>,
    /// Alias for `--out`.
    #[usage(long, value_hint = ValueHint::DirPath)]
    pub(crate) cwd: Option<PathBuf>,
    /// Verify generated files match canonical `ai/` sources without modifying disk.
    #[usage(long)]
    pub(crate) check: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy ai review-copy`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct AiReviewCopyArgs {
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy ai crate-context`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct AiCrateContextArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Inspect a workspace or cached `$CARGO_HOME` dependency's `pub` API offline.
    #[usage(long = "crate", value_hint = ValueHint::Other)]
    pub(crate) crate_name: Option<String>,
    /// Write generated project context to `.unsloppy/crate-context.md`.
    #[usage(long)]
    pub(crate) write: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy hooks`.
#[derive(Debug, Args)]
#[usage(args_override_self = false, effect = "write")]
pub(crate) struct HooksArgs {
    /// Hook management subcommand (`install`; defaults to `install` when omitted).
    #[usage(subcommand)]
    pub(crate) action: Option<HooksSubcommand>,
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Target client provider.
    #[usage(long, default = "all", value_enum)]
    pub(crate) provider: HookProviderArg,
    /// Repository git hook backend (`git`, `hk`, or `both`).
    #[usage(long, default = "git", value_enum)]
    pub(crate) backend: HooksBackendArg,
    /// Preview hook changes without writing to disk.
    #[usage(long, conflicts("--check"))]
    pub(crate) dry_run: bool,
    /// Verify hooks are installed and in sync without writing to disk (exits 2 on drift).
    #[usage(long, conflicts("--dry-run"))]
    pub(crate) check: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Subcommands under `unsloppy hooks`.
#[derive(Debug, Subcommands)]
pub(crate) enum HooksSubcommand {
    /// Install, preview, or drift-check repository (`git` / `hk`) and AI client hooks.
    Install(AiHooksArgs),
}

/// Arguments for `unsloppy hooks install` and `unsloppy ai hooks`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "write",
    example(
        "unsloppy hooks install --backend hk --dry-run",
        help = "Preview hk.pkl pre-commit and pre-push hook generation"
    ),
    example(
        "unsloppy hooks install --backend both --check",
        help = "Verify both git pre-commit and hk.pkl hooks are in sync"
    )
)]
pub(crate) struct AiHooksArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Target client provider.
    #[usage(long, default = "all", value_enum)]
    pub(crate) provider: HookProviderArg,
    /// Repository git hook backend (`git`, `hk`, or `both`).
    #[usage(long, default = "git", value_enum)]
    pub(crate) backend: HooksBackendArg,
    /// Preview hook changes without writing to disk.
    #[usage(long, conflicts("--check"))]
    pub(crate) dry_run: bool,
    /// Verify hooks are installed and in sync without writing to disk (exits 2 on drift).
    #[usage(long, conflicts("--dry-run"))]
    pub(crate) check: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy selftest`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct SelftestArgs {
    /// Preserve the temporary scratch directory on disk for manual inspection.
    #[usage(long)]
    pub(crate) keep: bool,
    /// Emit structured JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy completions`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct CompletionsArgs {
    /// Target shell for completion script generation.
    #[usage(value_enum)]
    pub(crate) shell: ShellArg,
}

pub(crate) fn convert_inspect(args: InspectArgs) -> Result<Command, String> {
    let output = if args.json {
        CliOutput::Json
    } else {
        CliOutput::Human
    };
    if args.diff {
        let mut iter = args.paths.into_iter();
        let Some(base) = iter.next() else {
            return Err("Option `--diff` requires two receipt paths: `--diff <base-receipt.json> <head-receipt.json>`. Run `unsloppy inspect --help` for examples.".to_string());
        };
        let Some(head) = iter.next() else {
            return Err("Option `--diff` requires two receipt paths: `--diff <base-receipt.json> <head-receipt.json>`. Run `unsloppy inspect --help` for examples.".to_string());
        };
        if let Some(extra) = iter.next() {
            return Err(format!(
                "Unexpected positional argument '{}'. `--diff` expects exactly two receipt paths. Run `unsloppy inspect --help`.",
                extra.display()
            ));
        }
        return Ok(Command::Inspect {
            root: args.cwd,
            receipt: PathBuf::from(".unsloppy/receipt.json"),
            diff: Some((base, head)),
            output,
        });
    }

    let mut iter = args.paths.into_iter();
    let receipt = iter
        .next()
        .unwrap_or_else(|| PathBuf::from(".unsloppy/receipt.json"));
    if let Some(extra) = iter.next() {
        return Err(format!(
            "Unexpected positional argument '{}'. To compare two receipts, pass `--diff <base-receipt.json> <head-receipt.json>`. Run `unsloppy inspect --help`.",
            extra.display()
        ));
    }
    Ok(Command::Inspect {
        root: args.cwd,
        receipt,
        diff: None,
        output,
    })
}

pub(crate) fn convert_waive(args: WaiveArgs) -> Command {
    Command::Waive {
        root: args.cwd,
        rule: args.rule,
        reason: args.reason,
        file: args.file,
        expires_on: args.expires,
        output: if args.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    }
}

pub(crate) fn convert_ai(args: AiArgs) -> Command {
    match args.action {
        AiSubcommand::Sync(s) => Command::AiSync {
            out: s.out.or(s.cwd).unwrap_or_else(|| PathBuf::from(".")),
            mode: if s.check {
                SyncMode::Check
            } else {
                SyncMode::Write
            },
            output: if s.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        AiSubcommand::ReviewCopy(r) => Command::AiReviewCopy {
            output: if r.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        AiSubcommand::CrateContext(c) => Command::AiCrateContext {
            root: c.cwd,
            crate_name: c.crate_name,
            mode: if c.write {
                CrateContextMode::WriteFile
            } else {
                CrateContextMode::PrintOnly
            },
            output: if c.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        AiSubcommand::Hooks(h) => convert_hooks_install(h),
    }
}

pub(crate) fn convert_hooks(args: HooksArgs) -> Command {
    match args.action {
        Some(HooksSubcommand::Install(h)) => convert_hooks_install(h),
        None => convert_hooks_install(AiHooksArgs {
            cwd: args.cwd,
            provider: args.provider,
            backend: args.backend,
            dry_run: args.dry_run,
            check: args.check,
            json: args.json,
        }),
    }
}

fn convert_hooks_install(h: AiHooksArgs) -> Command {
    Command::AiHooks {
        root: h.cwd,
        provider: h.provider.into_provider(),
        backend: h.backend.into_backend(),
        mode: if h.check {
            HookMode::Check
        } else if h.dry_run {
            HookMode::DryRun
        } else {
            HookMode::Apply
        },
        output: if h.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    }
}

pub(crate) const fn convert_selftest(args: &SelftestArgs) -> Command {
    Command::Selftest {
        keep: if args.keep {
            SelftestKeepMode::Keep
        } else {
            SelftestKeepMode::Cleanup
        },
        output: if args.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    }
}

pub(crate) const fn convert_completions(args: &CompletionsArgs) -> Command {
    Command::Completions {
        target: args.shell.into_target(),
    }
}
