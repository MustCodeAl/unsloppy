//! Grouping, filtering, verbosity, and output-shaping flags for `unsloppy check`.

use unsloppy_report::organize::{FalsePositiveFilter, FindingFilter, GroupBy};
use unsloppy_report::render_opts::{RenderOptions, Verbosity};
use unsloppy_schema::types::OutputFormat;
use usage_rs::{ArgGroup, Args};

use super::args_enums::{
    CertaintyArg, ComplexityArg, FalsePositivesArg, FindingTypeArg, GroupByArg, SeverityArg,
    StageArg, ToolFilterArg,
};

/// Mutually exclusive verbosity switches (`-q`/`--quiet` vs `-v`/`--verbose`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ArgGroup)]
#[usage(name = "verbosity")]
pub(crate) enum VerbosityGroup {
    /// Short/quiet token-saving output (1 line per finding; minimal JSON keys).
    #[usage(short = 'q', long = "quiet")]
    Quiet,
    /// Verbose diagnostic output (includes Why, Code snippets, full facets, FP notes, concurrency summary).
    #[usage(short = 'v', long = "verbose")]
    Verbose,
}

impl VerbosityGroup {
    pub(crate) const fn into_verbosity(self) -> Verbosity {
        match self {
            Self::Quiet => Verbosity::Quiet,
            Self::Verbose => Verbosity::Verbose,
        }
    }
}

/// Mutually exclusive shorthand output-format switches (`--agent`, `--json`, `--jsonl`, `--md`, `--tsv`, `--compact`, `--sarif`, `--github`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ArgGroup)]
#[usage(name = "output_format")]
pub(crate) enum CheckFormatGroup {
    /// Shorthand for `--format agent` (zero-ANSI rule-deduplicated brief with snippets, waves, and next actions).
    Agent,
    /// Shorthand for `--format json`.
    Json,
    /// Shorthand for `--format jsonl` (1 JSON finding per line).
    Jsonl,
    /// Shorthand for `--format md` (grouped Markdown tables).
    #[usage(long = "md")]
    Md,
    /// Shorthand for `--format tsv` (token-efficient tab-separated values).
    Tsv,
    /// Shorthand for `--format compact` (ultra-dense pipe-delimited records).
    Compact,
    /// Shorthand for `--format sarif`.
    Sarif,
    /// Shorthand for `--format github`.
    Github,
}

impl CheckFormatGroup {
    pub(crate) const fn into_format(self) -> OutputFormat {
        match self {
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

/// Triage, organization, verbosity, and output-shaping flags flattened into `CheckArgs`.
#[derive(Debug, Args)]
pub(crate) struct CheckTriageArgs {
    /// Organize findings by dimension.
    #[usage(long, value_enum)]
    pub(crate) group_by: Option<GroupByArg>,
    /// Output verbosity (`-q`/`--quiet` or `-v`/`--verbose`).
    #[usage(arg_group)]
    pub(crate) verbosity: Option<VerbosityGroup>,
    /// Comma-separated JSON finding fields to emit (e.g. `rule_id,file,line,fix,certainty`).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) fields: Vec<String>,
    /// Comma-separated top-level JSON sections to emit (e.g. `summary,facets,organized,findings`).
    #[usage(long, delimiter = ',', value_hint = ValueHint::Other)]
    pub(crate) sections: Vec<String>,
    /// Filter to an exact rule ID (case-insensitive).
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) rule: Option<String>,
    /// Filter to files whose path contains this substring.
    #[usage(long, value_hint = ValueHint::Other)]
    pub(crate) file: Option<String>,
    /// Filter to files inside this directory prefix.
    #[usage(long, alias = "dir", value_hint = ValueHint::DirPath)]
    pub(crate) directory: Option<String>,
    /// Filter to a workspace member / crate / package root (e.g. `crates/api`).
    #[usage(long, value_hint = ValueHint::DirPath)]
    pub(crate) workspace: Option<String>,
    /// Filter by analyzer/tool.
    #[usage(long, value_enum)]
    pub(crate) tool: Option<ToolFilterArg>,
    /// Filter by severity.
    #[usage(long, value_enum)]
    pub(crate) severity: Option<SeverityArg>,
    /// Filter by semantic finding type.
    #[usage(long = "type", value_enum)]
    pub(crate) finding_type: Option<FindingTypeArg>,
    /// Filter by fix complexity.
    #[usage(long, value_enum)]
    pub(crate) complexity: Option<ComplexityArg>,
    /// Filter by pipeline stage.
    #[usage(long, value_enum)]
    pub(crate) stage: Option<StageArg>,
    /// Filter by certainty.
    #[usage(long, value_enum)]
    pub(crate) certainty: Option<CertaintyArg>,
    /// Possible false-positive policy.
    #[usage(long, value_enum)]
    pub(crate) false_positives: Option<FalsePositivesArg>,
}

/// Converts parsed `CheckTriageArgs` into typed `FindingFilter` and `RenderOptions`.
pub(crate) fn convert_check_triage(a: CheckTriageArgs) -> (FindingFilter, RenderOptions) {
    let filter = FindingFilter {
        rule: a.rule,
        file: a.file,
        directory: a.directory,
        workspace: a.workspace,
        tool: a.tool.map(|t| t.as_str().to_string()),
        severity: a.severity.map(SeverityArg::into_severity),
        finding_type: a.finding_type.map(|t| t.as_str().to_string()),
        complexity: a.complexity.map(|c| c.as_str().to_string()),
        stage: a.stage.map(|s| s.as_str().to_string()),
        certainty: a.certainty.map(|c| c.as_str().to_string()),
        false_positives: a
            .false_positives
            .map_or(FalsePositiveFilter::Include, FalsePositivesArg::into_filter),
    };
    let render = RenderOptions {
        group_by: a.group_by.map_or(GroupBy::Rule, GroupByArg::into_group_by),
        verbosity: a
            .verbosity
            .map_or(Verbosity::Normal, VerbosityGroup::into_verbosity),
        fields: a.fields,
        sections: a.sections,
    };
    (filter, render)
}
