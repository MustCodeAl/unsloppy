//! `usage-rs` `ValueEnum` definitions for all CLI flag and positional enums (zero manual string matching).

use unsloppy_harnesses::hooks::{HookProvider, HooksBackend};
use unsloppy_report::batch_script::{BatchScriptFormat, BatchScriptScope};
use unsloppy_report::organize::{FalsePositiveFilter, GroupBy};
use unsloppy_schema::types::{Lang, OutputFormat, Phase};
use unsloppy_sys::ColorChoice;
use usage_rs::ValueEnum;
use usage_rs::complete::Shell;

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
    /// Structured, zero-ANSI rule-deduplicated brief built for AI coding agents.
    #[usage(alias = "llm")]
    Agent,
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
            Self::Agent => OutputFormat::Agent,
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
    pub(crate) const fn into_severity(self) -> unsloppy_schema::types::Severity {
        match self {
            Self::Error => unsloppy_schema::types::Severity::Error,
            Self::Warning => unsloppy_schema::types::Severity::Warning,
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

/// Hook installer target provider (`unsloppy hooks install --provider`).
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
    Hk,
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
            Self::Hk => HookProvider::Hk,
            Self::All => HookProvider::All,
        }
    }
}

/// Repository hook backend (`unsloppy hooks install --backend git|hk|both`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum HooksBackendArg {
    /// Standard `.git/hooks/pre-commit` shell script.
    Git,
    /// First-class `hk` (`hk.jdx.dev`) `hk.pkl` configuration.
    Hk,
    /// Install both `.git/hooks/pre-commit` and `hk.pkl`.
    Both,
}

impl HooksBackendArg {
    pub(crate) const fn into_backend(self) -> HooksBackend {
        match self {
            Self::Git => HooksBackend::Git,
            Self::Hk => HooksBackend::Hk,
            Self::Both => HooksBackend::Both,
        }
    }
}

use usage_ide_completions::IdeTarget;

/// Target MCP export format generated by `usage-mcp-bridge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpBridgeTarget {
    Schema,
    Rmcp,
    RustSdk,
}

/// Target completion or MCP export format for `unsloppy completions <shell>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompletionTarget {
    Shell(Shell),
    Ide(IdeTarget),
    McpBridge(McpBridgeTarget),
}

/// Shell or IDE-style terminal target for `unsloppy completions <shell>`.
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
    /// Warp Terminal TypeScript completion spec (`withfig/autocomplete` `Fig.Spec`).
    Warp,
    /// Microsoft Inshellisense TypeScript completion spec (`withfig/autocomplete` `Fig.Spec`).
    Inshellisense,
    /// Microsoft Inshellisense JSON completion spec.
    #[usage(name = "inshellisense-json")]
    InshellisenseJson,
    /// Carapace multi-shell YAML completion spec (`carapace-spec`).
    Carapace,
    /// Nushell typed `export extern` completion module.
    #[usage(visible_alias = "nu")]
    Nushell,
    /// Warp Terminal Workflows YAML (`~/.warp/workflows/unsloppy.yaml`).
    #[usage(name = "warp-workflows")]
    WarpWorkflows,
    /// Generic open-source `withfig/autocomplete` (`Fig.Spec`) TypeScript spec.
    Fig,
    /// JSON MCP tool descriptor catalog generated via `usage-mcp-bridge`.
    #[usage(name = "mcp-schema")]
    McpSchema,
    /// Generated `rmcp` MCP server Rust module via `usage-mcp-bridge`.
    #[usage(name = "mcp-rmcp")]
    McpRmcp,
    /// Generated `rust-mcp-sdk` MCP server Rust module via `usage-mcp-bridge`.
    #[usage(name = "mcp-rust-sdk")]
    McpRustSdk,
}

impl ShellArg {
    pub(crate) const fn into_target(self) -> CompletionTarget {
        match self {
            Self::Bash => CompletionTarget::Shell(Shell::Bash),
            Self::Zsh => CompletionTarget::Shell(Shell::Zsh),
            Self::Fish => CompletionTarget::Shell(Shell::Fish),
            Self::Powershell => CompletionTarget::Shell(Shell::PowerShell),
            Self::Elvish => CompletionTarget::Shell(Shell::Elvish),
            Self::Warp => CompletionTarget::Ide(IdeTarget::Warp),
            Self::Inshellisense => CompletionTarget::Ide(IdeTarget::Inshellisense),
            Self::InshellisenseJson => CompletionTarget::Ide(IdeTarget::InshellisenseJson),
            Self::Carapace => CompletionTarget::Ide(IdeTarget::Carapace),
            Self::Nushell => CompletionTarget::Ide(IdeTarget::Nushell),
            Self::WarpWorkflows => CompletionTarget::Ide(IdeTarget::WarpWorkflows),
            Self::Fig => CompletionTarget::Ide(IdeTarget::Fig),
            Self::McpSchema => CompletionTarget::McpBridge(McpBridgeTarget::Schema),
            Self::McpRmcp => CompletionTarget::McpBridge(McpBridgeTarget::Rmcp),
            Self::McpRustSdk => CompletionTarget::McpBridge(McpBridgeTarget::RustSdk),
        }
    }
}

/// Target batch remediation script format (`unsloppy plan --script`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum BatchScriptFormatArg {
    /// Python 3 AST-first (tree-sitter-rust + ast-grep-py, stdlib fallback) dry-run/apply script with unified diff preview.
    #[usage(visible_alias = "py")]
    Python,
    /// Standalone Node.js / Bun ESM dry-run/apply script with diff preview.
    #[usage(visible_alias = "bun", alias = "js", alias = "mjs")]
    Node,
    /// Zero-dependency POSIX `/bin/sh` wave inspector and verification runner.
    #[usage(visible_alias = "sh", alias = "posix")]
    Shell,
    /// File-disjoint multi-agent swarm prompt with wave and serial-barrier checklists.
    #[usage(visible_alias = "swarm", alias = "md")]
    Prompt,
}

impl BatchScriptFormatArg {
    pub(crate) const fn into_format(self) -> BatchScriptFormat {
        match self {
            Self::Python => BatchScriptFormat::Python,
            Self::Node => BatchScriptFormat::Node,
            Self::Shell => BatchScriptFormat::Shell,
            Self::Prompt => BatchScriptFormat::Prompt,
        }
    }
}

/// Rule inclusion scope for `unsloppy plan --script-scope`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[usage(ignore_case)]
pub(crate) enum BatchScriptScopeArg {
    /// Include all rule groups (safe mechanical auto-transforms + contextual inspection).
    All,
    /// Include only mechanical-replace rule groups safe for scripted removal/rewriting.
    #[usage(visible_alias = "mechanical")]
    MechanicalOnly,
    /// Include only P0/P1 blocking findings (Wave A).
    #[usage(visible_alias = "blockers")]
    BlockersOnly,
}

impl BatchScriptScopeArg {
    pub(crate) const fn into_scope(self) -> BatchScriptScope {
        match self {
            Self::All => BatchScriptScope::All,
            Self::MechanicalOnly => BatchScriptScope::MechanicalOnly,
            Self::BlockersOnly => BatchScriptScope::BlockersOnly,
        }
    }
}
