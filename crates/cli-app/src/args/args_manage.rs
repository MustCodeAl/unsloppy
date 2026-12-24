//! `usage-rs` arguments for `install`, `upgrade` (`update`), `uninstall`, and `config`.

use std::path::PathBuf;

use usage_rs::{Args, ValueEnum};

/// Install/upgrade/uninstall backend method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum InstallMethodArg {
    /// Auto-detect (`mise` if installed, else `cargo` / active binary location).
    Auto,
    /// Manage via `mise` prebuilt releases (`github:MustCodeAl/unsloppy`).
    Mise,
    /// Build/install via Cargo using your system `rustc` (no pinned toolchain download).
    Cargo,
    /// Install/remove standalone prebuilt GitHub release tarball (`scripts/install.sh`).
    Archive,
}

/// Arguments for `unsloppy install`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "write",
    example(
        "unsloppy install --all",
        help = "Install binary, agent/git hooks, and MCP registrations in one step"
    )
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "usage-rs derives one bool field per CLI switch flag"
)]
pub(crate) struct InstallArgs {
    /// Target repository directory for optional `--hooks` (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Installation method.
    #[usage(long, default = "auto", value_enum)]
    pub(crate) method: InstallMethodArg,
    /// Specific release version or tag (e.g. `v0.6.0`).
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) version: Option<String>,
    /// Also install verification hooks for detected AI clients and git.
    #[usage(long)]
    pub(crate) hooks: bool,
    /// Also register the `unsloppy` MCP server across supported clients.
    #[usage(long)]
    pub(crate) mcp: bool,
    /// Shorthand for `--hooks --mcp`.
    #[usage(long)]
    pub(crate) all: bool,
    /// Preview planned steps without modifying the machine.
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit structured JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy upgrade` (alias: `update`).
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "write",
    example(
        "unsloppy upgrade --check",
        help = "Check if a newer unsloppy release is available"
    )
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "usage-rs derives one bool field per CLI switch flag"
)]
pub(crate) struct UpgradeArgs {
    /// Working directory for update checks (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Override auto-detected install method.
    #[usage(long, default = "auto", value_enum)]
    pub(crate) method: InstallMethodArg,
    /// Target release version or tag (defaults to latest GitHub release).
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) version: Option<String>,
    /// Check for updates without installing.
    #[usage(long)]
    pub(crate) check: bool,
    /// Reinstall even when already at the target version.
    #[usage(long)]
    pub(crate) force: bool,
    /// Preview planned upgrade commands without running them.
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit structured JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy uninstall`.
#[derive(Debug, Args)]
#[usage(
    args_override_self = false,
    effect = "destructive",
    example(
        "unsloppy uninstall --dry-run",
        help = "Preview what uninstall would remove"
    )
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "usage-rs derives one bool field per CLI switch flag"
)]
pub(crate) struct UninstallArgs {
    /// Working directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Override auto-detected install method.
    #[usage(long, default = "auto", value_enum)]
    pub(crate) method: InstallMethodArg,
    /// Also remove `unsloppy` MCP registrations (user scope).
    #[usage(long)]
    pub(crate) mcp: bool,
    /// Remove binary and all user-scope MCP registrations.
    #[usage(long)]
    pub(crate) all: bool,
    /// Preview planned removal without modifying disk.
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit structured JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}
