//! `usage-rs` `ValueEnum` definitions for all CLI flag and positional enums (zero manual string matching).

use ai_harness::hooks::HookProvider;
use core_contract::types::{Lang, OutputFormat, Phase};
use core_io::ColorChoice;
use core_receipt::organize::{FalsePositiveFilter, GroupBy};
use usage_rs::ValueEnum;
use usage_rs::complete::Shell;

use super::args_mcp::{McpClientFilter, McpProvider, McpScope};

/// Terminal ANSI color policy (`--color`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum ColorArg {
    /// Emit ANSI colors only when writing to a color-capable TTY.
    Auto,
    /// Always emit standard 16-color ANSI codes.
    Always,
    /// Never emit ANSI escape codes.
    Never,
}

impl ColorArg {
    pub(crate) const fn into_choice(self) -> ColorChoice {
        match self {
            Self::Auto => ColorChoice::Auto,
            Self::Always => ColorChoice::Always,
            Self::Never => ColorChoice::Never,
        }
    }
}

/// Target language pack for `check`, `gate`, `pre-commit`, `post-build`, `pre-pr`, and `plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum LangArg {
    /// Rust source, Cargo manifests, and workspace checks.
    Rust,
    /// Go source, modules, and architecture boundary checks.
    Go,
    /// TypeScript / frontend checks.
    #[usage(visible_alias = "ts")]
    Typescript,
    /// Cross-language backend-to-frontend wire contract checks.
    Wire,
}

impl LangArg {
    pub(crate) const fn into_lang(self) -> Lang {
        match self {
            Self::Rust => Lang::Rust,
            Self::Go => Lang::Go,
            Self::Typescript => Lang::TypeScript,
            Self::Wire => Lang::CrossWire,
        }
    }
}

/// Extended language filter including `agnostic` for `unsloppy rules`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum LangFilterArg {
    /// Rust rules.
    Rust,
    /// Go rules.
    Go,
    /// TypeScript rules.
    #[usage(visible_alias = "ts")]
    Typescript,
    /// Cross-language wire contract rules.
    Wire,
    /// Language-agnostic repository rules.
    Agnostic,
}

impl LangFilterArg {
    pub(crate) const fn into_lang(self) -> Lang {
        match self {
            Self::Rust => Lang::Rust,
            Self::Go => Lang::Go,
            Self::Typescript => Lang::TypeScript,
            Self::Wire => Lang::CrossWire,
            Self::Agnostic => Lang::Agnostic,
        }
    }
}

/// Rendered output format for `check` and `pre-commit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum OutputFormatArg {
    /// Human-readable terminal output.
    Human,
    /// Structured JSON report.
    Json,
    /// Newline-delimited JSON (one finding per line).
    #[usage(alias = "ndjson")]
    Jsonl,
    /// Grouped Markdown tables.
    #[usage(visible_alias = "markdown")]
    Md,
    /// Token-efficient tab-separated values.
    Tsv,
    /// Ultra-dense pipe-delimited records.
    Compact,
    /// SARIF v2.1.0 security/analysis interchange format.
    Sarif,
    /// GitHub Actions workflow command annotations.
    Github,
}

impl OutputFormatArg {
    pub(crate) const fn into_format(self) -> OutputFormat {
        match self {
            Self::Human => OutputFormat::Human,
            Self::Json => OutputFormat::Json,
            Self::Jsonl => OutputFormat::Jsonl,
            Self::Md => OutputFormat::Markdown,
            Self::Tsv => OutputFormat::Tsv,
            Self::Compact => OutputFormat::Compact,
            Self::Sarif => OutputFormat::Sarif,
            Self::Github => OutputFormat::Github,
        }
    }
}

/// Verification phase accepted by `unsloppy gate --phase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum GatePhaseArg {
    /// Pure static deterministic checks (zero compiler or AI).
    #[usage(alias = "precommit")]
    PreCommit,
    /// Static checks plus compiler, linter, test, and doc checks.
    #[usage(alias = "postbuild")]
    PostBuild,
    /// Full pre-PR verification gate and receipt regression checks.
    #[usage(alias = "prepr")]
    PrePr,
}

impl GatePhaseArg {
    pub(crate) const fn into_phase(self) -> Phase {
        match self {
            Self::PreCommit => Phase::PreCommit,
            Self::PostBuild => Phase::PostBuild,
            Self::PrePr => Phase::PrePr,
        }
    }
}

/// Grouping dimension for `check --group-by` and `plan --group-by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum GroupByArg {
    /// Semantic category (security, architecture, reliability, etc.).
    Type,
    /// Relative source file path.
    File,
    /// Parent directory prefix.
    Directory,
    /// Workspace member or package root.
    Workspace,
    /// Analyzer or companion tool.
    Tool,
    /// Finding severity (error or warning).
    Severity,
    /// Target language pack.
    Language,
    /// Fix complexity band.
    Complexity,
    /// Lifecycle stage.
    Stage,
    /// Heuristic confidence tier.
    Certainty,
    /// Possible false-positive status.
    FalsePositive,
    /// Remediation priority tier (P0-P3).
    Priority,
    /// Exact rule ID.
    Rule,
}

impl GroupByArg {
    pub(crate) const fn into_group_by(self) -> GroupBy {
        match self {
            Self::Type => GroupBy::Type,
            Self::File => GroupBy::File,
            Self::Directory => GroupBy::Directory,
            Self::Workspace => GroupBy::Workspace,
            Self::Tool => GroupBy::Tool,
            Self::Severity => GroupBy::Severity,
            Self::Language => GroupBy::Language,
            Self::Complexity => GroupBy::Complexity,
            Self::Stage => GroupBy::Stage,
            Self::Certainty => GroupBy::Certainty,
            Self::FalsePositive => GroupBy::FalsePositive,
            Self::Priority => GroupBy::Priority,
            Self::Rule => GroupBy::Rule,
        }
    }
}

/// Finding severity filter (`--severity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum SeverityArg {
    /// Error-severity findings.
    Error,
    /// Warning-severity findings.
    Warning,
}

impl SeverityArg {
    pub(crate) const fn into_severity(self) -> core_contract::types::Severity {
        match self {
            Self::Error => core_contract::types::Severity::Error,
            Self::Warning => core_contract::types::Severity::Warning,
        }
    }
}

/// Fix complexity filter (`--complexity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum ComplexityArg {
    Trivial,
    Moderate,
    Structural,
}

impl ComplexityArg {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Trivial => "trivial",
            Self::Moderate => "moderate",
            Self::Structural => "structural",
        }
    }
}

/// Pipeline stage filter (`--stage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum StageArg {
    PreCommit,
    PostBuild,
    PrePr,
    Review,
}

impl StageArg {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::PreCommit => "pre-commit",
            Self::PostBuild => "post-build",
            Self::PrePr => "pre-pr",
            Self::Review => "review",
        }
    }
}

/// Confidence filter (`--certainty`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum CertaintyArg {
    High,
    Medium,
    Low,
}

impl CertaintyArg {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }
}

/// Possible false-positive policy (`--false-positives`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum FalsePositivesArg {
    Include,
    Only,
    Exclude,
}

impl FalsePositivesArg {
    pub(crate) const fn into_filter(self) -> FalsePositiveFilter {
        match self {
            Self::Include => FalsePositiveFilter::Include,
            Self::Only => FalsePositiveFilter::Only,
            Self::Exclude => FalsePositiveFilter::Exclude,
        }
    }
}

/// Semantic finding category filter (`--type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum FindingTypeArg {
    Security,
    Waiver,
    Architecture,
    Complexity,
    Reliability,
    DeadCode,
    Hygiene,
}

impl FindingTypeArg {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::Waiver => "waiver",
            Self::Architecture => "architecture",
            Self::Complexity => "complexity",
            Self::Reliability => "reliability",
            Self::DeadCode => "dead-code",
            Self::Hygiene => "hygiene",
        }
    }
}

/// Analyzer/tool filter (`--tool`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum ToolFilterArg {
    Unsloppy,
    Tokensave,
    Deslopfy,
    DeslopPlease,
    Antislop,
    CustomRule,
}

impl ToolFilterArg {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Unsloppy => "unsloppy",
            Self::Tokensave => "tokensave",
            Self::Deslopfy => "deslopfy",
            Self::DeslopPlease => "deslop-please",
            Self::Antislop => "antislop",
            Self::CustomRule => "custom-rule",
        }
    }
}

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

/// Hook installer target provider (`unsloppy ai hooks --provider`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum HookProviderArg {
    #[usage(alias = "claude-code")]
    Claude,
    Codex,
    Cursor,
    #[usage(visible_alias = "agy")]
    Antigravity,
    Git,
    All,
}

impl HookProviderArg {
    pub(crate) const fn into_provider(self) -> HookProvider {
        match self {
            Self::Claude => HookProvider::Claude,
            Self::Codex => HookProvider::Codex,
            Self::Cursor => HookProvider::Cursor,
            Self::Antigravity => HookProvider::Antigravity,
            Self::Git => HookProvider::Git,
            Self::All => HookProvider::All,
        }
    }
}

/// Shell target for `unsloppy completions <shell>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum ShellArg {
    /// Bourne Again SHell.
    Bash,
    /// Z shell.
    Zsh,
    /// Friendly interactive shell.
    Fish,
    /// PowerShell.
    #[usage(visible_alias = "pwsh")]
    Powershell,
    /// Elvish shell.
    Elvish,
}

impl ShellArg {
    pub(crate) const fn into_shell(self) -> Shell {
        match self {
            Self::Bash => Shell::Bash,
            Self::Zsh => Shell::Zsh,
            Self::Fish => Shell::Fish,
            Self::Powershell => Shell::PowerShell,
            Self::Elvish => Shell::Elvish,
        }
    }
}
