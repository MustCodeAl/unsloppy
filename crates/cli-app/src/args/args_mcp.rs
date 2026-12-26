//! Shared CLI output flags and `usage-rs` argument definitions for `unsloppy mcp`.

use usage_rs::{Args, Subcommands, ValueEnum};

/// Target MCP client config format (`unsloppy mcp print --client`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum McpClientArg {
    /// Claude Code (`.mcp.json` or `~/.claude.json`).
    #[usage(alias = "claude-code")]
    Claude,
    /// OpenAI Codex (`~/.codex/config.toml`).
    Codex,
    /// Cursor IDE (`.cursor/mcp.json` or `~/.cursor/mcp.json`).
    Cursor,
    /// Google Antigravity (`mcp_config.json`).
    #[usage(visible_alias = "agy", alias = "google-antigravity")]
    Antigravity,
    /// Print configs for every supported client.
    All,
}

impl McpClientArg {
    pub(crate) const fn into_filter(self) -> McpClientFilter {
        match self {
            Self::Claude => McpClientFilter::Claude,
            Self::Codex => McpClientFilter::Codex,
            Self::Cursor => McpClientFilter::Cursor,
            Self::Antigravity => McpClientFilter::Antigravity,
            Self::All => McpClientFilter::All,
        }
    }
}

/// Target MCP provider (`unsloppy mcp install|uninstall --provider`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum McpProviderArg {
    #[usage(alias = "claude-code")]
    Claude,
    Codex,
    Cursor,
    #[usage(visible_alias = "agy", alias = "google-antigravity")]
    Antigravity,
    #[usage(alias = "both")]
    All,
}

impl McpProviderArg {
    pub(crate) const fn into_provider(self) -> McpProvider {
        match self {
            Self::Claude => McpProvider::Claude,
            Self::Codex => McpProvider::Codex,
            Self::Cursor => McpProvider::Cursor,
            Self::Antigravity => McpProvider::Antigravity,
            Self::All => McpProvider::All,
        }
    }
}

/// MCP registration scope (`--scope`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum McpScopeArg {
    User,
    Project,
    Local,
}

impl McpScopeArg {
    pub(crate) const fn into_scope(self) -> McpScope {
        match self {
            Self::User => McpScope::User,
            Self::Project => McpScope::Project,
            Self::Local => McpScope::Local,
        }
    }
}

/// Output encoding for subcommands supporting human text or structured JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CliOutput {
    /// Human-readable terminal text.
    Human,
    /// Structured RFC-8259 JSON.
    Json,
}

/// Whether `unsloppy gate` fails with exit code 2 when the emitted receipt is `TAINTED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaintPolicy {
    /// Exit solely based on executed step results and `--strict`.
    Allow,
    /// Exit 2 whenever `receipt.tainted` is true.
    Reject,
}

/// Whether `unsloppy mcp print` also includes a companion `tokensave` MCP server block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpTokensaveMode {
    UnsloppyOnly,
    WithTokensave,
}

/// Target MCP client config format for `unsloppy mcp print`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpClientFilter {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    All,
}

/// Target CLI/config provider for `unsloppy mcp install|uninstall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpProvider {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    All,
}

/// MCP registration scope (`user`, `project`, or `local`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpScope {
    User,
    Project,
    Local,
}

/// Whether `unsloppy mcp install|uninstall` executes or prints commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpDryRun {
    Execute,
    DryRun,
}

/// Parsed `unsloppy mcp` action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum McpAction {
    Serve,
    Print {
        client: McpClientFilter,
        tokensave: McpTokensaveMode,
    },
    Status {
        output: CliOutput,
    },
    Install {
        provider: McpProvider,
        scope: McpScope,
        dry_run: McpDryRun,
        output: CliOutput,
    },
    Uninstall {
        provider: McpProvider,
        scope: McpScope,
        dry_run: McpDryRun,
        output: CliOutput,
    },
}

/// `unsloppy mcp` arguments parsed by `usage-rs`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct McpArgs {
    /// Optional MCP action (defaults to `serve` when omitted).
    #[usage(subcommand)]
    pub(crate) action: Option<McpSubcommand>,
}

/// Subcommands under `unsloppy mcp`.
#[derive(Debug, Subcommands)]
pub(crate) enum McpSubcommand {
    /// Run the `rmcp 3.17` stdio MCP server.
    Serve,
    /// Print ready-to-paste MCP client configuration snippets.
    Print(McpPrintArgs),
    /// Check MCP registration and `tokensave` status across clients.
    Status(McpStatusArgs),
    /// Register `unsloppy` MCP server with Claude Code, Codex, Cursor, or Antigravity.
    Install(McpMutateArgs),
    /// Remove `unsloppy` MCP server registration from Claude Code, Codex, Cursor, or Antigravity.
    Uninstall(McpMutateArgs),
}

/// Arguments for `unsloppy mcp print`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct McpPrintArgs {
    /// Target client config format.
    #[usage(long, default = "all", value_enum)]
    pub(crate) client: McpClientArg,
    /// Also include the companion `tokensave` MCP server block in printed configs.
    #[usage(long)]
    pub(crate) with_tokensave: bool,
}

/// Arguments for `unsloppy mcp status`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct McpStatusArgs {
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `unsloppy mcp install` and `unsloppy mcp uninstall`.
#[derive(Debug, Args)]
#[usage(args_override_self = false)]
pub(crate) struct McpMutateArgs {
    /// Target provider to register or remove.
    #[usage(long, value_enum)]
    pub(crate) provider: McpProviderArg,
    /// Registration scope.
    #[usage(long, default = "user", value_enum)]
    pub(crate) scope: McpScopeArg,
    /// Preview exact commands or config edits without modifying disk.
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

pub(crate) const fn convert_mcp_args(args: McpArgs) -> McpAction {
    match args.action {
        None | Some(McpSubcommand::Serve) => McpAction::Serve,
        Some(McpSubcommand::Print(p)) => McpAction::Print {
            client: p.client.into_filter(),
            tokensave: if p.with_tokensave {
                McpTokensaveMode::WithTokensave
            } else {
                McpTokensaveMode::UnsloppyOnly
            },
        },
        Some(McpSubcommand::Status(s)) => McpAction::Status {
            output: if s.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        Some(McpSubcommand::Install(m)) => McpAction::Install {
            provider: m.provider.into_provider(),
            scope: m.scope.into_scope(),
            dry_run: if m.dry_run {
                McpDryRun::DryRun
            } else {
                McpDryRun::Execute
            },
            output: if m.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        Some(McpSubcommand::Uninstall(m)) => McpAction::Uninstall {
            provider: m.provider.into_provider(),
            scope: m.scope.into_scope(),
            dry_run: if m.dry_run {
                McpDryRun::DryRun
            } else {
                McpDryRun::Execute
            },
            output: if m.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
    }
}
