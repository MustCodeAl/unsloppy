//! Fast in-memory single-file AST + D0 analyzer and diagnostic delta engine for [`super::state::LiveWorkspace`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use unsloppy_engine::pack::{LanguagePack, ScanContext};
use unsloppy_policy::waiver::{apply_waivers, load_project_waivers};
use unsloppy_scan::rules::scan_core_per_file;
use unsloppy_scan::walker::{ScannedFile, new_in_memory_file, normalize_slash_path};
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::time::today_ymd;
use unsloppy_schema::types::{Finding, Lang, RepoConfig, Severity, Waiver};

/// Enriched live diagnostic carrying exact 1-based line and column coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LiveDiagnostic {
    /// Repository-relative POSIX file path.
    pub file: String,
    /// 1-based source line number.
    pub line: usize,
    /// 1-based source column number.
    pub col: usize,
    /// Rule identifier (for example `RUST_PROD_UNWRAP` or `UI_EM_DASH`).
    pub rule_id: String,
    /// Diagnostic severity (`error` or `warning`).
    pub severity: String,
    /// Detected language family.
    pub lang: String,
    /// Concise statement of what failed.
    pub message: String,
    /// Rationale explaining why this rule matters.
    pub why: String,
    /// Concrete remediation guidance.
    pub fix: String,
    /// Single-line source excerpt.
    pub snippet: String,
}

impl LiveDiagnostic {
    /// Returns `true` when this diagnostic has `error` severity.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.severity == "error"
    }
}

/// Output of analyzing a single in-memory buffer or disk file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileAnalysisResult {
    /// FNV-1a-64 hex hash of the analyzed file content.
    pub content_hash: String,
    /// FNV-1a-64 hex hash of the active [`RepoConfig`].
    pub config_hash: String,
    /// Sorted, waived live diagnostics for this file.
    pub diagnostics: Vec<LiveDiagnostic>,
}

/// Comparison between a draft buffer's diagnostics and the last saved on-disk version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct BufferDelta {
    /// Diagnostics introduced in the unsaved draft buffer.
    pub newly_introduced: Vec<LiveDiagnostic>,
    /// Pre-existing on-disk diagnostics fixed by the draft buffer.
    pub resolved: Vec<LiveDiagnostic>,
    /// Diagnostics present in both the saved file and the draft buffer.
    pub unchanged: Vec<LiveDiagnostic>,
}

/// Computes a deterministic FNV-1a-64 hash over `content`.
#[must_use]
pub fn hash_content(content: &str) -> String {
    fnv1a_64_hex(content.as_bytes())
}

/// Computes a deterministic FNV-1a-64 hash over the fields of [`RepoConfig`] that affect D0 rules.
#[must_use]
pub fn compute_config_hash(config: &RepoConfig) -> String {
    unsloppy_engine::native_cache::compute_engine_epoch(config)
}

/// Normalizes a user-supplied file path into a clean repository-relative POSIX path.
#[must_use]
pub fn normalize_rel_path(root: &Path, raw: &str) -> String {
    let trimmed = raw.trim();
    let candidate = Path::new(trimmed);
    let rel = if candidate.is_absolute() {
        candidate.strip_prefix(root).map_or_else(
            |_| trimmed.to_string(),
            |p| p.to_string_lossy().into_owned(),
        )
    } else {
        trimmed.to_string()
    };
    normalize_slash_path(&rel)
        .trim_start_matches('/')
        .to_string()
}

/// Evaluates a single file's UTF-8 `content` completely in memory without writing to disk.
///
/// Reuses `unsloppy-scan` core/UI/Twelve-Factor/GHA rules and every matching in-process
/// [`LanguagePack`] (`syn` for Rust, `oxc` for TypeScript/JS, `tree-sitter-go` for Go, and
/// `scraper`/`cssparser` for HTML/CSS).
#[must_use]
pub fn analyze_buffer_in_memory(
    root: &Path,
    rel_path: &str,
    content: &str,
    config: &RepoConfig,
    packs: &[&dyn LanguagePack],
) -> FileAnalysisResult {
    let normalized = normalize_rel_path(root, rel_path);
    let content_hash = hash_content(content);
    let config_hash = compute_config_hash(config);
    let virtual_file = new_in_memory_file(root, &normalized, content.to_string());
    let disabled: BTreeSet<&str> = config.disabled_rules.iter().map(String::as_str).collect();

    let single_slice = std::slice::from_ref(&virtual_file);
    let core_results = scan_core_per_file(&[&virtual_file], config);
    let mut raw_findings: Vec<Finding> = Vec::new();
    let mut inline_waivers = Vec::new();
    for mut item in core_results {
        raw_findings.append(&mut item.findings);
        inline_waivers.append(&mut item.inline_waivers);
    }

    let scan_ctx = ScanContext {
        root,
        files: single_slice,
        config,
    };
    for &pack in packs {
        if pack_applies_to_file(pack, &virtual_file) {
            let scan = pack.scan_static(&scan_ctx);
            raw_findings.extend(
                scan.findings
                    .into_iter()
                    .filter(|f| !disabled.contains(f.rule_id.as_str())),
            );
        }
    }

    let (mut project_waivers, _) = load_project_waivers(root);
    append_config_exceptions(config, &mut project_waivers);
    let mut existing = BTreeSet::new();
    existing.insert(normalized);
    let waived = apply_waivers(
        raw_findings,
        &project_waivers,
        &inline_waivers,
        &existing,
        &today_ymd(),
    );

    let lines: Vec<&str> = content.lines().collect();
    let mut diagnostics: Vec<LiveDiagnostic> = waived
        .active_findings
        .into_iter()
        .map(|finding| to_live_diagnostic(finding, &lines))
        .collect();
    sort_diagnostics(&mut diagnostics);

    FileAnalysisResult {
        content_hash,
        config_hash,
        diagnostics,
    }
}

/// Computes `newly_introduced`, `resolved`, and `unchanged` diagnostic deltas between `baseline` and `current`.
#[must_use]
pub fn diff_diagnostics(baseline: &[LiveDiagnostic], current: &[LiveDiagnostic]) -> BufferDelta {
    let mut base_counts: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();
    for diag in baseline {
        *base_counts
            .entry((&diag.rule_id, &diag.message, &diag.snippet))
            .or_insert(0) += 1;
    }

    let mut newly_introduced = Vec::new();
    let mut unchanged = Vec::new();
    let mut matched_counts: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();

    for diag in current {
        let key = (
            diag.rule_id.as_str(),
            diag.message.as_str(),
            diag.snippet.as_str(),
        );
        let available = base_counts.get(&key).copied().unwrap_or(0);
        let used = matched_counts.entry(key).or_insert(0);
        if *used < available {
            *used += 1;
            unchanged.push(diag.clone());
        } else {
            newly_introduced.push(diag.clone());
        }
    }

    let mut cur_counts: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();
    for diag in current {
        *cur_counts
            .entry((&diag.rule_id, &diag.message, &diag.snippet))
            .or_insert(0) += 1;
    }
    let mut seen_base: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();
    let mut resolved = Vec::new();
    for diag in baseline {
        let key = (
            diag.rule_id.as_str(),
            diag.message.as_str(),
            diag.snippet.as_str(),
        );
        let remaining = cur_counts.get(&key).copied().unwrap_or(0);
        let used = seen_base.entry(key).or_insert(0);
        if *used < remaining {
            *used += 1;
        } else {
            resolved.push(diag.clone());
        }
    }

    BufferDelta {
        newly_introduced,
        resolved,
        unchanged,
    }
}

/// Sorts diagnostics deterministically by severity (`error` first), file, line, column, and rule ID.
pub fn sort_diagnostics(diagnostics: &mut [LiveDiagnostic]) {
    diagnostics.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.col.cmp(&b.col))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
}

fn severity_rank(severity: &str) -> u8 {
    if severity == "error" { 0 } else { 1 }
}

fn pack_applies_to_file(pack: &dyn LanguagePack, file: &ScannedFile) -> bool {
    match pack.lang() {
        Lang::CrossWire => unsloppy_scan::is_compiled_app_lang(file.lang),
        other => file.lang == other,
    }
}

fn append_config_exceptions(config: &RepoConfig, waivers: &mut Vec<Waiver>) {
    for ex in &config.exceptions {
        for path in &ex.paths {
            waivers.push(Waiver {
                rule: ex.rule.clone(),
                reason: ex.reason.clone(),
                file: Some(path.clone()),
                added_at: "unsloppy.toml".to_string(),
                expires_on: ex.expires_on.clone(),
            });
        }
    }
}

fn to_live_diagnostic(finding: Finding, lines: &[&str]) -> LiveDiagnostic {
    let col = estimate_column(&finding, lines);
    LiveDiagnostic {
        file: finding.file,
        line: finding.line,
        col,
        rule_id: finding.rule_id,
        severity: match finding.severity {
            Severity::Error => "error".to_string(),
            Severity::Warning => "warning".to_string(),
        },
        lang: finding.lang.as_str().to_string(),
        message: finding.what,
        why: finding.why,
        fix: finding.fix,
        snippet: finding.snippet,
    }
}

fn estimate_column(finding: &Finding, lines: &[&str]) -> usize {
    let Some(raw_line) = finding
        .line
        .checked_sub(1)
        .and_then(|idx| lines.get(idx).copied())
    else {
        return 1;
    };
    let rule = finding.rule_id.as_str();
    let needle = if rule.contains("UNWRAP") {
        Some(".unwrap(")
    } else if rule.contains("EXPECT") {
        Some(".expect(")
    } else if rule.contains("DBG") || rule.contains("DEBUG_MACRO") {
        Some("dbg!(")
    } else if rule.contains("ALLOW") {
        Some("allow(")
    } else if rule.contains("EM_DASH") {
        Some("\u{2014}")
    } else if rule.contains("TODO") {
        Some("todo!(")
    } else if rule.contains("CLONE") {
        Some(".clone()")
    } else {
        None
    };

    if let Some(tok) = needle
        && let Some(byte_pos) = raw_line.find(tok)
    {
        return raw_line[..byte_pos].chars().count() + 1;
    }
    let trimmed = finding.snippet.trim();
    if !trimmed.is_empty()
        && let Some(byte_pos) = raw_line.find(trimmed)
    {
        return raw_line[..byte_pos].chars().count() + 1;
    }
    raw_line.chars().take_while(|c| c.is_whitespace()).count() + 1
}
