//! Typed `rmcp::schemars::JsonSchema` parameter and output-schema definitions for all `unsloppy_*` MCP tools.

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// Accepts either a JSON array of strings or a comma-separated string.
#[derive(Debug, Clone, JsonSchema)]
#[schemars(untagged)]
#[expect(
    dead_code,
    reason = "variants exist to emit the accepted JSON Schema union while Deserialize parses into Vec<String>"
)]
enum StringListSchema {
    CommaSeparated(String),
    Array(Vec<String>),
}

/// Optional repository directory parameter shared by workspace tools.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct CwdParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
}

/// Parameters for `unsloppy_check`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "MCP JSON-RPC wire DTO exposes independent boolean parameters in its JSON Schema"
)]
pub struct CheckParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Language filter: `rust`, `go`, `typescript` (`ts`), or `wire`.
    pub lang: Option<String>,
    /// Only scan uncommitted/untracked files (default: false).
    #[serde(default)]
    pub changed: bool,
    /// Exact repo-relative file paths to scan (comma-separated or JSON array).
    #[serde(default, deserialize_with = "de_string_list")]
    #[schemars(with = "Option<StringListSchema>")]
    pub files: Vec<String>,
    /// Report only findings on lines touched in `git diff --unified=0` plus untracked files (default: false).
    #[serde(default)]
    pub hunks_only: bool,
    /// Run D0 native checks plus Turso-cached companions only, skipping uncached heavy companion subprocesses (default: false).
    #[serde(default)]
    pub fast: bool,
    /// Include expanded triage sections (`facets`, `organized`, `by_file`, `batch_hints`, `concurrency_plan`) in `structuredContent` (default: false).
    #[serde(default)]
    pub include_details: bool,
    /// Treat warnings as errors when setting `isError` (default: false).
    #[serde(default)]
    pub strict: bool,
    /// Return counts/score only without per-finding details (default: false).
    #[serde(default)]
    pub summary_only: bool,
    /// Text format: `agent` (default in MCP), `human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, or `github`.
    pub format: Option<String>,
    /// Output detail: `quiet`, `normal`, or `verbose` (default in MCP for full rule-deduped context).
    pub verbosity: Option<String>,
    /// Organize by: `type`, `file`, `directory`, `workspace`, `tool`, `severity`, `language`, `complexity`, `stage`, `certainty`, `false-positive`, `priority`, or `rule`.
    pub group_by: Option<String>,
    /// Comma-separated or array of finding fields to keep for token-shaped output.
    #[serde(default, deserialize_with = "de_string_list")]
    #[schemars(with = "Option<StringListSchema>")]
    pub fields: Vec<String>,
    /// Comma-separated or array of top-level sections to keep.
    #[serde(default, deserialize_with = "de_string_list")]
    #[schemars(with = "Option<StringListSchema>")]
    pub sections: Vec<String>,
    /// Exact rule ID filter (case-insensitive).
    pub rule: Option<String>,
    /// File path substring filter.
    pub file: Option<String>,
    /// Directory prefix filter.
    pub directory: Option<String>,
    /// Workspace/crate/package filter.
    pub workspace: Option<String>,
    /// Tool filter: `unsloppy`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, or `custom-rule`.
    pub tool: Option<String>,
    /// Severity filter: `error` or `warning`.
    pub severity: Option<String>,
    /// Category: `security`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, or `hygiene`.
    #[serde(rename = "type")]
    pub finding_type: Option<String>,
    /// Fix complexity: `trivial`, `moderate`, or `structural`.
    pub complexity: Option<String>,
    /// Pipeline stage: `pre-commit`, `post-build`, `pre-pr`, or `review`.
    pub stage: Option<String>,
    /// Confidence: `high`, `medium`, or `low`.
    pub certainty: Option<String>,
    /// Possible false-positive policy: `include`, `only`, or `exclude`.
    pub false_positives: Option<String>,
    /// Max findings before truncating (default: 50).
    pub max_findings: Option<usize>,
}

/// Parameters for `unsloppy_gate`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct GateParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Verification phase: `pre-commit`, `post-build` (default), or `pre-pr`.
    pub phase: Option<String>,
    /// Optional language filter: `rust`, `go`, `typescript`, `ts`, or `wire`.
    pub lang: Option<String>,
    /// Fail on warnings or degraded steps when optional tools are missing (default: false).
    #[serde(default)]
    pub strict: bool,
    /// Optional relative path to write verification receipt JSON.
    pub receipt: Option<String>,
    /// Optional comma-separated or array of deep Rust tools (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `anneal`, `hakari`, `vet`, `rust-anything`, `fast-anything`, `all`).
    #[serde(default, deserialize_with = "de_string_list")]
    #[schemars(with = "Option<StringListSchema>")]
    pub with: Vec<String>,
}

/// Parameters for `unsloppy_inspect`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct InspectParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Single receipt path to inspect (default: `.unsloppy/receipt.json` with fallback to `.deslop/receipt.json`).
    pub receipt: Option<String>,
    /// Base receipt path for diffing (must be provided together with `head`).
    pub base: Option<String>,
    /// Head receipt path for diffing (must be provided together with `base`).
    pub head: Option<String>,
}

/// Parameters for `unsloppy_ai_sync`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct AiSyncParams {
    /// Target directory path (default: '.').
    pub cwd: Option<String>,
    /// Check drift read-only without writing files (default: false).
    #[serde(default)]
    pub check: bool,
}

/// Parameters for `unsloppy_selftest`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct SelftestParams {
    /// Preserve temporary scratch fixtures on disk for manual inspection (default: false).
    #[serde(default)]
    pub keep: bool,
}

/// Parameters for `unsloppy_crate_context`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct CrateContextParams {
    /// Rust repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Optional crate package name to inspect its `pub` API offline from workspace or `$CARGO_HOME`.
    pub crate_name: Option<String>,
    /// Write rendered project context atomically to `.unsloppy/crate-context.md` (default: false).
    #[serde(default)]
    pub write: bool,
}

/// Parameters for `unsloppy_timings`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct TimingsParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Optional explicit path to `cargo-timing*.html`.
    pub file: Option<String>,
}

/// Parameters for `unsloppy_rules`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct RulesParams {
    /// Optional language filter: `rust`, `go`, `typescript`, `ts`, `wire`, or `agnostic`.
    pub lang: Option<String>,
    /// Optional case-insensitive keyword filter across rule IDs, summaries, rationales, and fixes.
    pub query: Option<String>,
}

/// Parameters for `unsloppy_init`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct InitParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Write missing starter config files atomically (default: false, dry-run preview).
    #[serde(default)]
    pub apply: bool,
}

/// Parameters for `unsloppy_hooks_install`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct HooksInstallParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Target client: `claude`, `codex`, `cursor`, `antigravity`, `git`, or `all` (default: `all`).
    pub provider: Option<String>,
    /// Write hook config changes atomically (default: false, dry-run preview).
    #[serde(default)]
    pub apply: bool,
}

/// Parameters for `unsloppy_batch_script`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct BatchScriptParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Optional language filter: `rust`, `go`, `typescript` (`ts`), or `wire`.
    pub lang: Option<String>,
    /// Scan only uncommitted/untracked files (default: false).
    #[serde(default)]
    pub changed: bool,
    /// Target script format: `python` (default), `node`, `shell`, or `prompt`.
    pub format: Option<String>,
    /// Inclusion scope: `all` (default), `mechanical-only`, or `blockers-only`.
    pub scope: Option<String>,
    /// Optional allow-list of rule IDs (comma-separated or JSON array).
    #[serde(default, deserialize_with = "de_string_list")]
    #[schemars(with = "Option<StringListSchema>")]
    pub rules: Vec<String>,
    /// Include findings flagged as likely false positives (default: false).
    #[serde(default)]
    pub include_false_positives: bool,
    /// Optional post-edit verification command override.
    pub verify_cmd: Option<String>,
}

const fn default_true() -> bool {
    true
}

/// Parameters for `unsloppy_history`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct HistoryParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Maximum number of recent persisted Turso runs to return (default: 10, clamped to 1..=50).
    pub limit: Option<usize>,
    /// Diff the latest 2 persisted runs for score delta, fixed, and newly introduced findings (default: true).
    #[serde(default = "default_true")]
    pub diff_latest: bool,
}

impl Default for HistoryParams {
    fn default() -> Self {
        Self {
            cwd: None,
            limit: None,
            diff_latest: true,
        }
    }
}

/// Empty parameter object for parameterless tools such as `unsloppy_review_copy`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct EmptyParams {}

/// Optional target scope argument shared by guided prompts.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct PromptTargetParams {
    /// Optional file, crate, module, compiler error (e.g. E0382), or review scope.
    pub target: Option<String>,
}

/// Output schema for `unsloppy_doctor`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DoctorOutputSchema {
    pub blocking: bool,
    pub checks: Vec<Value>,
}

/// Output schema for `unsloppy_check`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CheckOutputSchema {
    pub files_scanned: usize,
    pub errors: usize,
    pub warnings: usize,
    pub waived_count: usize,
    pub score: u32,
    pub duration_ms: u64,
    pub total_findings: usize,
    pub shown_findings: usize,
    pub truncated: bool,
    pub verbosity: String,
    pub findings: Vec<Value>,
    pub next_actions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_stats: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_preexisting_findings: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facets: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organized: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_file: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_hints: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concurrency_plan: Option<Map<String, Value>>,
}

/// Output schema for `unsloppy_history`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HistoryOutputSchema {
    pub store_exists: bool,
    pub total_returned: usize,
    pub runs: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<Map<String, Value>>,
}

/// Output schema for `unsloppy_gate`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GateOutputSchema {
    pub status: String,
    pub tainted: bool,
    pub verified_steps: Vec<Value>,
    pub failed_steps: Vec<Value>,
}

/// Output schema for `unsloppy_inspect`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InspectOutputSchema {
    pub mode: String,
}

/// Output schema for `unsloppy_deps`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DepsOutputSchema {
    pub total_packages: usize,
    pub duplicate_crates: Map<String, Value>,
    pub native_tls_crates: Vec<Value>,
    pub git_crates: Vec<Value>,
    pub declared_features: Map<String, Value>,
}

/// Output schema for `unsloppy_ai_sync`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AiSyncOutputSchema {
    pub in_sync: bool,
    pub total_files: usize,
    pub drifted: Vec<String>,
}

/// Output schema for `unsloppy_review_copy`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ReviewCopyOutputSchema {
    pub packet_markdown: String,
}

/// Output schema for `unsloppy_selftest`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SelftestOutputSchema {
    pub passed: bool,
    pub total: usize,
    pub caught: usize,
    pub failed: usize,
    pub rows: Vec<Value>,
}

/// Output schema for `unsloppy_crate_context`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CrateContextOutputSchema {
    pub markdown: String,
}

/// Output schema for `unsloppy_dsm`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DsmOutputSchema {
    pub order: Vec<String>,
    pub upper_violations: Vec<Value>,
    pub metrics: Vec<Value>,
}

/// Output schema for `unsloppy_timings`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TimingsOutputSchema {
    pub source_file: String,
    pub slowest_units: Vec<Value>,
}

/// Output schema for `unsloppy_rules`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RulesOutputSchema {
    pub total: usize,
    pub rules: Vec<Value>,
}

/// Output schema for `unsloppy_init`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InitOutputSchema {
    pub mode: String,
    pub actions: Vec<Value>,
}

/// Output schema for `unsloppy_hooks_install`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HooksInstallOutputSchema {
    pub dry_run: bool,
    pub actions: Vec<Value>,
}

/// Output schema for `unsloppy_batch_script`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BatchScriptOutputSchema {
    pub format: String,
    pub filename: String,
    pub included_groups: usize,
    pub included_findings: usize,
    pub mechanical_groups: usize,
    pub contextual_groups: usize,
    pub excluded_false_positives: usize,
    pub verify_cmd: String,
    pub content: String,
}

fn de_string_list<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
        Null,
    }
    let items = match Option::<OneOrMany>::deserialize(deserializer)? {
        Some(OneOrMany::Many(vec)) => vec,
        Some(OneOrMany::One(raw)) => raw.split(',').map(ToString::to_string).collect(),
        Some(OneOrMany::Null) | None => Vec::new(),
    };
    Ok(items
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}
