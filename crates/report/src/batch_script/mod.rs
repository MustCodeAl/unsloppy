//! Runnable, wave-ordered, atomic batch-fix script generators for Python, Node/Bun, POSIX shell,
//! and multi-agent swarm prompts.
//!
//! Unlike brittle regex one-liners, generated scripts:
//! - separate **Wave A** (`P0`/`P1` blockers) from **Wave B** (`P2`/`P3` cleanup) and isolate
//!   manifest/structural files into a serial barrier;
//! - process edits bottom-up per file (`lines_desc`) so earlier edits never shift later line numbers;
//! - preview unified diffs in default dry-run mode and write atomically via same-directory temp
//!   files preserving permissions when `--apply` is passed;
//! - apply only safe deterministic transforms for `mechanical-replace` rules while printing exact
//!   `±2`-line context and guidance for contextual/structural refactors without mutating them.

mod templates;
mod templates_node;
mod templates_py;
mod templates_sh;
mod types;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Value, json};
use types::{ParallelSafety, ScriptGroup, ScriptSite, ScriptTarget};
use unsloppy_schema::types::{Finding, Lang};

use crate::batch_hints::{BatchEditHint, build_batch_hints, rule_verify_cmd};
use crate::concurrency::{
    DisjointShardPlan, build_concurrency_plan_json, partition_disjoint_shards,
};
use crate::organize::classify_finding;

/// Target format emitted by [`generate_batch_script`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BatchScriptFormat {
    /// Python 3 AST-first (`tree-sitter-rust` + `ast-grep-py`, `stdlib` fallback) dry-run/apply script with unified diff preview.
    #[default]
    Python,
    /// Standalone Node.js / Bun ESM dry-run/apply script with diff preview.
    Node,
    /// Zero-dependency POSIX `/bin/sh` wave inspector and verification runner.
    Shell,
    /// File-disjoint multi-agent / swarm prompt with wave & serial-barrier checklists.
    Prompt,
}

impl BatchScriptFormat {
    /// Parses a case-insensitive format name (`python`/`py`, `node`/`bun`/`js`/`mjs`, `shell`/`sh`, `prompt`/`md`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "python" | "py" => Some(Self::Python),
            "node" | "bun" | "js" | "mjs" => Some(Self::Node),
            "shell" | "sh" | "posix" => Some(Self::Shell),
            "prompt" | "md" | "markdown" | "swarm" => Some(Self::Prompt),
            _ => None,
        }
    }

    /// Stable lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Node => "node",
            Self::Shell => "shell",
            Self::Prompt => "prompt",
        }
    }

    /// Default filename suggested when saving the generated artifact to disk.
    #[must_use]
    pub const fn default_filename(self) -> &'static str {
        match self {
            Self::Python => "unsloppy_batch_fix.py",
            Self::Node => "unsloppy_batch_fix.mjs",
            Self::Shell => "unsloppy_batch_fix.sh",
            Self::Prompt => "unsloppy_swarm_prompt.md",
        }
    }
}

impl fmt::Display for BatchScriptFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which rule classes to include in a generated batch script.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BatchScriptScope {
    /// Include all matching rule groups (mechanical auto-transforms + contextual/structural context).
    #[default]
    All,
    /// Include only `mechanical-replace` rule groups safe for scripted removal/rewriting.
    MechanicalOnly,
    /// Include only `P0`/`P1` blocking findings (Wave A).
    BlockersOnly,
}

impl BatchScriptScope {
    /// Parses a case-insensitive scope name (`all`, `mechanical`/`mechanical-only`, `blockers`/`blockers-only`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "mechanical" | "mechanical-only" | "mechanical_only" => Some(Self::MechanicalOnly),
            "blockers" | "blockers-only" | "blockers_only" => Some(Self::BlockersOnly),
            _ => None,
        }
    }

    /// Stable lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::MechanicalOnly => "mechanical-only",
            Self::BlockersOnly => "blockers-only",
        }
    }
}

/// Whether findings flagged as likely false positives are included in generated scripts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BatchScriptFalsePositives {
    /// Exclude likely false positives from generated remediation plans (default).
    #[default]
    Exclude,
    /// Keep all findings including likely false positives.
    Include,
}

/// Configuration builder for [`generate_batch_script`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchScriptOptions {
    /// Target script format (default: [`BatchScriptFormat::Python`]).
    pub format: BatchScriptFormat,
    /// Rule scope filter (default: [`BatchScriptScope::All`]).
    pub scope: BatchScriptScope,
    /// False-positive inclusion policy (default: [`BatchScriptFalsePositives::Exclude`]).
    pub false_positives: BatchScriptFalsePositives,
    /// Optional explicit allow-list of rule IDs (case-insensitive). Empty includes all rules in scope.
    pub rules: Vec<String>,
    /// Maximum production file line budget referenced in agent prompts (default: `450`).
    pub max_file_lines: usize,
    /// Optional explicit post-edit verification command override.
    pub verify_cmd: Option<String>,
}

impl Default for BatchScriptOptions {
    fn default() -> Self {
        Self {
            format: BatchScriptFormat::Python,
            scope: BatchScriptScope::All,
            false_positives: BatchScriptFalsePositives::Exclude,
            rules: Vec::new(),
            max_file_lines: 450,
            verify_cmd: None,
        }
    }
}

impl BatchScriptOptions {
    /// Creates options targeting `format` with safe defaults.
    #[must_use]
    pub fn new(format: BatchScriptFormat) -> Self {
        Self {
            format,
            ..Self::default()
        }
    }

    /// Sets the target output [`BatchScriptFormat`].
    #[must_use]
    pub const fn format(mut self, format: BatchScriptFormat) -> Self {
        self.format = format;
        self
    }

    /// Sets which rule groups are included ([`BatchScriptScope`]).
    #[must_use]
    pub const fn scope(mut self, scope: BatchScriptScope) -> Self {
        self.scope = scope;
        self
    }

    /// Controls whether likely false positives are excluded or included.
    #[must_use]
    pub const fn false_positives(mut self, policy: BatchScriptFalsePositives) -> Self {
        self.false_positives = policy;
        self
    }

    /// Restricts generation to specific rule IDs (case-insensitive).
    #[must_use]
    pub fn rules<I, S>(mut self, rules: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.rules = rules.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the max production file line budget quoted in generated swarm prompts.
    #[must_use]
    pub const fn max_file_lines(mut self, lines: usize) -> Self {
        self.max_file_lines = lines;
        self
    }

    /// Overrides the trailing verification command emitted by the script.
    #[must_use]
    pub fn verify_cmd(mut self, cmd: impl Into<String>) -> Self {
        self.verify_cmd = Some(cmd.into());
        self
    }
}

/// Generated batch-fix script artifact and structured metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedBatchScript {
    /// Script format emitted.
    pub format: BatchScriptFormat,
    /// Suggested filename (for example `unsloppy_batch_fix.py`).
    pub filename: &'static str,
    /// Complete script or prompt text ready to execute or write to disk.
    pub content: String,
    /// Number of rule groups embedded in the script.
    pub included_groups: usize,
    /// Number of findings embedded in the script.
    pub included_findings: usize,
    /// Number of `mechanical-replace` groups eligible for safe `--apply` auto-transforms.
    pub mechanical_groups: usize,
    /// Number of contextual/structural groups emitted in inspect-only mode.
    pub contextual_groups: usize,
    /// Number of likely false-positive findings excluded before generation.
    pub excluded_false_positives: usize,
    /// Post-edit verification command invoked at the end of the script.
    pub verify_cmd: String,
}

impl GeneratedBatchScript {
    /// Serializes this generated script and its metadata into a JSON object.
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        json!({
            "format": self.format.as_str(),
            "filename": self.filename,
            "included_groups": self.included_groups,
            "included_findings": self.included_findings,
            "mechanical_groups": self.mechanical_groups,
            "contextual_groups": self.contextual_groups,
            "excluded_false_positives": self.excluded_false_positives,
            "verify_cmd": self.verify_cmd,
            "content": self.content,
        })
    }
}

/// Generates a runnable, wave-ordered, atomic batch-fix script or swarm prompt from `findings`.
#[must_use]
pub fn generate_batch_script(
    findings: &[Finding],
    options: &BatchScriptOptions,
) -> GeneratedBatchScript {
    let mut excluded_false_positives = 0usize;
    let allowed_rules: BTreeSet<String> = options
        .rules
        .iter()
        .map(|r| r.trim().to_ascii_uppercase())
        .filter(|r| !r.is_empty())
        .collect();

    let mut filtered: Vec<Finding> = Vec::with_capacity(findings.len());
    for f in findings {
        if options.false_positives == BatchScriptFalsePositives::Exclude
            && classify_finding(f).possible_false_positive
        {
            excluded_false_positives += 1;
            continue;
        }
        if !allowed_rules.is_empty() && !allowed_rules.contains(&f.rule_id.to_ascii_uppercase()) {
            continue;
        }
        filtered.push(f.clone());
    }

    let raw_hints = build_batch_hints(&filtered);
    let shard_plan = partition_disjoint_shards(&filtered);
    let total_parallel_shards = shard_plan.parallel_shards.len();
    let groups = build_script_groups(&raw_hints, &filtered, &shard_plan, options.scope);
    let verify_cmd = resolve_verify_cmd(&groups, options.verify_cmd.as_deref());
    let concurrency = build_concurrency_plan_json(&filtered);

    let included_groups = groups.len();
    let included_findings: usize = groups.iter().map(|g| g.count).sum();
    let mechanical_groups = groups
        .iter()
        .filter(|g| g.patch_kind == "mechanical-replace")
        .count();
    let contextual_groups = included_groups.saturating_sub(mechanical_groups);

    let content = match options.format {
        BatchScriptFormat::Python => {
            templates_py::render_python(&groups, total_parallel_shards, &verify_cmd)
        }
        BatchScriptFormat::Node => {
            templates_node::render_node(&groups, total_parallel_shards, &verify_cmd)
        }
        BatchScriptFormat::Shell => {
            templates_sh::render_shell(&groups, total_parallel_shards, &verify_cmd)
        }
        BatchScriptFormat::Prompt => {
            templates::render_prompt(&groups, &concurrency, options.max_file_lines, &verify_cmd)
        }
    };

    GeneratedBatchScript {
        format: options.format,
        filename: options.format.default_filename(),
        content,
        included_groups,
        included_findings,
        mechanical_groups,
        contextual_groups,
        excluded_false_positives,
        verify_cmd,
    }
}

fn build_script_groups(
    hints: &[BatchEditHint],
    findings: &[Finding],
    shard_plan: &DisjointShardPlan,
    scope: BatchScriptScope,
) -> Vec<ScriptGroup> {
    type SiteMap<'a> = BTreeMap<(&'a str, &'a str), BTreeMap<usize, (String, String)>>;
    let mut shard_by_file: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
    for s in &shard_plan.serial_shards {
        for f in &s.owned_files {
            shard_by_file.insert(f.as_str(), (0, s.shard_id.as_str()));
        }
    }
    for (idx, s) in shard_plan.parallel_shards.iter().enumerate() {
        for f in &s.owned_files {
            shard_by_file.insert(f.as_str(), (idx + 1, s.shard_id.as_str()));
        }
    }

    let mut notes_index: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    let mut sites_index: SiteMap<'_> = BTreeMap::new();
    for f in findings {
        let key = (f.rule_id.as_str(), f.file.as_str());
        let entry = notes_index.entry(key).or_default();
        if entry.len() < 4 && !entry.iter().any(|existing| existing == &f.what) {
            entry.push(f.what.clone());
        }
        sites_index
            .entry(key)
            .or_default()
            .entry(f.line)
            .or_insert_with(|| (f.snippet.trim().to_string(), f.what.trim().to_string()));
    }

    hints
        .iter()
        .filter(|h| match scope {
            BatchScriptScope::All => true,
            BatchScriptScope::MechanicalOnly => h.patch_kind == "mechanical-replace",
            BatchScriptScope::BlockersOnly => matches!(h.priority, "P0" | "P1"),
        })
        .map(|h| {
            let wave = if matches!(h.priority, "P0" | "P1") {
                "A"
            } else {
                "B"
            };
            let targets = h
                .targets
                .iter()
                .map(|t| {
                    let key = (h.rule_id.as_str(), t.file.as_str());
                    let notes = notes_index.get(&key).cloned().unwrap_or_default();
                    let site_map = sites_index.get(&key);
                    let sites: Vec<ScriptSite> = t
                        .lines_desc
                        .iter()
                        .map(|&ln| {
                            let (snippet, what) = site_map
                                .and_then(|m| m.get(&ln))
                                .cloned()
                                .unwrap_or_default();
                            ScriptSite {
                                line: ln,
                                snippet,
                                what,
                            }
                        })
                        .collect();
                    let (shard, shard_id) = shard_by_file
                        .get(t.file.as_str())
                        .copied()
                        .unwrap_or((0, "serial-1"));
                    ScriptTarget {
                        file: t.file.clone(),
                        shard,
                        shard_id: shard_id.to_string(),
                        lines: t.lines.clone(),
                        lines_desc: t.lines_desc.clone(),
                        sites,
                        notes,
                    }
                })
                .collect();
            ScriptGroup {
                wave,
                rule_id: h.rule_id.clone(),
                lang: h.lang,
                severity: h.severity,
                priority: h.priority,
                count: h.count,
                action: h.action,
                patch_kind: h.patch_kind,
                parallel_safety: if h.parallel_safe {
                    ParallelSafety::ParallelSafe
                } else {
                    ParallelSafety::SerialBarrier
                },
                fix: h.fix.clone(),
                rule_verify_cmd: rule_verify_cmd(&h.rule_id),
                targets,
            }
        })
        .collect()
}

fn resolve_verify_cmd(groups: &[ScriptGroup], explicit: Option<&str>) -> String {
    if let Some(cmd) = explicit.filter(|s| !s.trim().is_empty()) {
        return cmd.to_string();
    }
    let langs: BTreeSet<Lang> = groups.iter().map(|g| g.lang).collect();
    if langs.len() == 1
        && let Some(&lang) = langs.iter().next()
    {
        return match lang {
            Lang::Rust => {
                "unsloppy check --changed --strict && cargo check --workspace --all-targets"
            }
            Lang::Go => "unsloppy check --changed --strict && go vet ./...",
            Lang::TypeScript => "unsloppy check --changed --strict && npx tsc --noEmit",
            Lang::Agnostic | Lang::CrossWire => "unsloppy check --changed --strict",
        }
        .to_string();
    }
    "unsloppy check --changed --strict".to_string()
}

#[cfg(test)]
mod tests {
    use unsloppy_schema::types::{Layer, Severity};

    use super::*;

    fn mk(rule_id: &str, lang: Lang, file: &str, line: usize, severity: Severity) -> Finding {
        Finding {
            rule_id: rule_id.to_string(),
            lang,
            layer: Layer::StaticD0,
            severity,
            file: file.to_string(),
            line,
            what: format!("hit for {rule_id}"),
            why: "test reason".to_string(),
            fix: format!("fix {rule_id}"),
            snippet: String::new(),
        }
    }

    #[test]
    fn generates_python_node_shell_and_prompt_with_wave_ordering_and_safe_escaping() {
        let findings = vec![
            mk(
                "RUST_DBG_MACRO",
                Lang::Rust,
                "src/it's_a.rs",
                12,
                Severity::Error,
            ),
            mk(
                "RUST_DBG_MACRO",
                Lang::Rust,
                "src/it's_a.rs",
                40,
                Severity::Error,
            ),
            mk(
                "RUST_CLONE_DENSITY",
                Lang::Rust,
                "src/b.rs",
                22,
                Severity::Warning,
            ),
        ];

        let py = generate_batch_script(
            &findings,
            &BatchScriptOptions::new(BatchScriptFormat::Python),
        );
        assert_eq!(py.filename, "unsloppy_batch_fix.py");
        assert_eq!(py.included_groups, 2);
        assert_eq!(py.mechanical_groups, 1);
        assert_eq!(py.contextual_groups, 1);
        assert!(py.content.contains("difflib.unified_diff"));
        assert!(py.content.contains("unsloppy check --changed --strict"));
        assert!(!py.content.contains("deslop check"));
        assert!(py.content.contains("RUST_DBG_MACRO"));
        assert!(py.content.contains("lines_desc"));
        assert!(py.content.contains("tree_sitter_rust"));
        assert!(py.content.contains("ast_grep_py"));
        assert!(py.content.contains("sg_span"));
        assert!(py.content.contains("parses_cleanly"));
        assert!(py.content.contains("edit_toml"));
        assert!(py.content.contains("filelock"));
        assert!(py.content.contains("pathspec"));
        assert!(py.content.contains("unidiff"));
        assert!(py.content.contains("rich.syntax"));
        assert!(!py.content.contains("@@PLAN_JSON@@"));
        assert!(!py.content.contains("@@VERIFY_CMD@@"));

        let js =
            generate_batch_script(&findings, &BatchScriptOptions::new(BatchScriptFormat::Node));
        assert_eq!(js.filename, "unsloppy_batch_fix.mjs");
        assert!(js.content.contains("fs.renameSync"));
        assert!(js.content.contains("unsloppy"));
        assert!(!js.content.contains("deslop_batch_fix"));

        let sh = generate_batch_script(
            &findings,
            &BatchScriptOptions::new(BatchScriptFormat::Shell),
        );
        assert_eq!(sh.filename, "unsloppy_batch_fix.sh");
        assert!(sh.content.contains("'src/it'\\''s_a.rs'"));
        assert!(sh.content.contains("Wave A"));

        let prompt = generate_batch_script(
            &findings,
            &BatchScriptOptions::new(BatchScriptFormat::Prompt).max_file_lines(400),
        );
        assert_eq!(prompt.filename, "unsloppy_swarm_prompt.md");
        assert!(prompt.content.contains("400 lines"));
        assert!(prompt.content.contains("Wave A"));
        assert!(prompt.content.contains("L40, L12"));
    }

    #[test]
    fn scope_and_rule_filters_restrict_generated_groups() {
        let findings = vec![
            mk(
                "RUST_DBG_MACRO",
                Lang::Rust,
                "src/a.rs",
                10,
                Severity::Error,
            ),
            mk(
                "RUST_CLONE_DENSITY",
                Lang::Rust,
                "src/b.rs",
                20,
                Severity::Warning,
            ),
        ];

        let mech = generate_batch_script(
            &findings,
            &BatchScriptOptions::new(BatchScriptFormat::Python)
                .scope(BatchScriptScope::MechanicalOnly),
        );
        assert_eq!(mech.included_groups, 1);
        assert_eq!(mech.mechanical_groups, 1);
        assert_eq!(mech.contextual_groups, 0);
        assert!(mech.content.contains("RUST_DBG_MACRO"));
        assert!(!mech.content.contains("RUST_CLONE_DENSITY"));

        let only_clone = generate_batch_script(
            &findings,
            &BatchScriptOptions::new(BatchScriptFormat::Prompt).rules(["rust_clone_density"]),
        );
        assert_eq!(only_clone.included_groups, 1);
        assert!(only_clone.content.contains("RUST_CLONE_DENSITY"));
        assert!(!only_clone.content.contains("RUST_DBG_MACRO"));
    }
}
