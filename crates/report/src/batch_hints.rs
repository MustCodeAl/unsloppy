//! Agent-oriented finding grouping and multi-tool batch-editing remediation hints.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use unsloppy_schema::types::{Finding, Lang, Severity};

pub use crate::organize::finding_priority;

/// Compact per-file summary for fast parallel agent triage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileFindingSummary {
    pub(crate) file: String,
    pub(crate) priority: &'static str,
    pub(crate) priority_rank: u8,
    pub(crate) errors: usize,
    pub(crate) warnings: usize,
    pub(crate) rules: Vec<String>,
    pub(crate) lines: Vec<usize>,
}

/// File and line numbers affected by a single rule (both ascending and bottom-up order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleFileTarget {
    pub(crate) file: String,
    pub(crate) lines: Vec<usize>,
    pub(crate) lines_desc: Vec<usize>,
    pub(crate) inspect_cmd: String,
}

/// Actionable, multi-tool batch-editing hint grouping repeated findings by rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchEditHint {
    pub(crate) rule_id: String,
    pub(crate) lang: Lang,
    pub(crate) severity: Severity,
    pub(crate) priority: &'static str,
    pub(crate) priority_rank: u8,
    pub(crate) priority_reason: &'static str,
    pub(crate) count: usize,
    pub(crate) strategy: &'static str,
    pub(crate) action: &'static str,
    pub(crate) patch_kind: &'static str,
    pub(crate) parallel_safe: bool,
    pub(crate) fix: String,
    pub(crate) targets: Vec<RuleFileTarget>,
    pub(crate) verify_cmd: String,
}

struct FileAcc<'a> {
    priority: &'static str,
    priority_rank: u8,
    errors: usize,
    warnings: usize,
    rules: BTreeSet<&'a str>,
    lines: BTreeSet<usize>,
}

struct RuleAcc<'a> {
    lang: Lang,
    severity: Severity,
    priority: &'static str,
    priority_rank: u8,
    priority_reason: &'static str,
    count: usize,
    fix: &'a str,
    by_file: BTreeMap<&'a str, BTreeSet<usize>>,
}

/// Summarizes findings by file (sorted by errors desc, total desc, path asc).
#[must_use]
pub(crate) fn summarize_by_file(findings: &[Finding]) -> Vec<FileFindingSummary> {
    let mut map: BTreeMap<&str, FileAcc<'_>> = BTreeMap::new();
    for f in findings {
        let (prio, rank, _) = finding_priority(f);
        let entry = map.entry(f.file.as_str()).or_insert_with(|| FileAcc {
            priority: prio,
            priority_rank: rank,
            errors: 0,
            warnings: 0,
            rules: BTreeSet::new(),
            lines: BTreeSet::new(),
        });
        if rank < entry.priority_rank {
            entry.priority = prio;
            entry.priority_rank = rank;
        }
        match f.severity {
            Severity::Error => entry.errors += 1,
            Severity::Warning => entry.warnings += 1,
        }
        entry.rules.insert(f.rule_id.as_str());
        entry.lines.insert(f.line);
    }
    let mut rows: Vec<FileFindingSummary> = map
        .into_iter()
        .map(|(file, acc)| FileFindingSummary {
            file: file.to_string(),
            priority: acc.priority,
            priority_rank: acc.priority_rank,
            errors: acc.errors,
            warnings: acc.warnings,
            rules: acc.rules.into_iter().map(ToString::to_string).collect(),
            lines: acc.lines.into_iter().collect(),
        })
        .collect();
    rows.sort_by(|a, b| {
        a.priority_rank
            .cmp(&b.priority_rank)
            .then_with(|| b.errors.cmp(&a.errors))
            .then_with(|| (b.errors + b.warnings).cmp(&(a.errors + a.warnings)))
            .then_with(|| a.file.cmp(&b.file))
    });
    rows
}

fn classify_patch_kind(rule_id: &str) -> &'static str {
    if is_structural_rule_id(rule_id) {
        "structural-split"
    } else if is_mechanical_rule_id(rule_id) {
        "mechanical-replace"
    } else {
        "contextual-refactor"
    }
}

pub(crate) fn is_structural_rule_id(rule_id: &str) -> bool {
    rule_id.contains("TOO_LONG")
        || rule_id.contains("LONG_FILE")
        || rule_id.contains("WIDE_DIRECTORY")
        || rule_id.contains("FIELD_LEAK")
        || rule_id.contains("TANGLE")
        || rule_id.contains("CYCLE")
        || rule_id.contains("SHALLOW")
        || rule_id.contains("LAYER")
        || matches!(
            rule_id,
            "RUST_PUB_STD_INTO_IMPL"
                | "RUST_AD_HOC_FROM_STR"
                | "RUST_BOX_DYN_ERROR_IN_LIB"
                | "RUST_STRING_ERROR_IN_LIB"
                | "RUST_RAW_BOOL_PARAM"
        )
}

fn is_mechanical_rule_id(rule_id: &str) -> bool {
    rule_id.contains("DBG")
        || rule_id.contains("CONSOLE")
        || rule_id.contains("FMT_PRINT_PROD")
        || rule_id.contains("ALLOW_ATTR")
        || rule_id.contains("ALLOW_WITHOUT_REASON")
        || rule_id.contains("ALLOW_OVER_EXPECT")
        || rule_id.contains("TODO")
        || matches!(
            rule_id,
            "CORE_COMMENT_SLOP"
                | "RUST_PUBLIC_MISSING_DEBUG"
                | "RUST_DOC_EXAMPLE_UNWRAP"
                | "RUST_DERIVABLE_STRUCT_BOUNDS"
        )
}

fn is_symbol_level_contextual_rule(rule_id: &str) -> bool {
    matches!(
        rule_id,
        "RUST_CUSTOM_ORD_DERIVED_EQ"
            | "RUST_ERROR_ENUM_NO_ERROR_IMPL"
            | "RUST_DROP_BLOCKING"
            | "RUST_SENSITIVE_FIELD_DEBUG"
    )
}

fn classify_wave_action(
    rule_id: &str,
    patch_kind: &str,
    file_count: usize,
    hit_count: usize,
) -> &'static str {
    if patch_kind == "structural-split" || is_symbol_level_contextual_rule(rule_id) {
        return "symbol-refactor";
    }
    if hit_count < 2 {
        return "targeted-edit";
    }
    if rule_id.starts_with("UI_") {
        return if file_count >= 4 || hit_count >= 8 {
            "python-script"
        } else {
            "batch-replace"
        };
    }
    if file_count == 1 {
        return "batch-replace";
    }
    if patch_kind == "mechanical-replace" {
        if rule_id.contains("TODO")
            || rule_id.contains("COMMENT")
            || rule_id == "RUST_DOC_EXAMPLE_UNWRAP"
            || file_count >= 5
        {
            return "python-script";
        }
        return "ast-rewrite";
    }
    if rule_id.contains("UNWRAP")
        || rule_id.contains("EXPECT")
        || rule_id.contains("PRINTLN")
        || rule_id.contains("EPRINTLN")
        || rule_id.contains("ALLOW")
        || rule_id == "RUST_UNBOUNDED_CHANNEL"
    {
        "ast-rewrite"
    } else if file_count >= 4 || hit_count >= 8 {
        "python-script"
    } else {
        "batch-replace"
    }
}

/// Builds a targeted single-rule verification command for agent output and generated batch scripts.
#[must_use]
pub(crate) fn rule_verify_cmd(rule_id: &str) -> String {
    format!("unsloppy check --rule {rule_id} --format agent --verbose")
}

fn lang_verify_cmd(lang: Lang) -> String {
    match lang {
        Lang::Rust => "unsloppy check --changed --strict && cargo check --workspace --all-targets",
        Lang::Go => "unsloppy check --changed --strict && go vet ./...",
        Lang::TypeScript => "unsloppy check --changed --strict && bunx tsc --noEmit",
        Lang::Agnostic | Lang::CrossWire => "unsloppy check --changed --strict",
    }
    .to_string()
}

fn build_inspect_cmd(file: &str, lines: &[usize]) -> String {
    let ranges: Vec<String> = lines
        .iter()
        .take(6)
        .map(|&ln| {
            let start = ln.saturating_sub(2).max(1);
            let end = ln.saturating_add(2);
            format!("{start},{end}p")
        })
        .collect();
    let escaped = file.replace('\'', "'\\''");
    if ranges.is_empty() {
        format!("nl -ba '{escaped}' | head -n 40")
    } else {
        format!("nl -ba '{escaped}' | sed -n '{}'", ranges.join(";"))
    }
}

fn tool_recipes_json(h: &BatchEditHint) -> Value {
    let files_joined = h
        .targets
        .iter()
        .map(|t| format!("'{}'", t.file.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ");
    let first_inspect = h
        .targets
        .first()
        .map_or_else(String::new, |t| t.inspect_cmd.clone());
    let apply_warning = match h.patch_kind {
        "structural-split" => {
            "Do NOT use blind regex replacement; extract cohesive sibling modules and update imports."
        }
        "contextual-refactor" => {
            "Inspect ±2 lines around every hit first; edit bottom-up (`lines_desc`) so line numbers never shift."
        }
        _ => {
            "Apply bottom-up (`lines_desc`) with atomic temp-file writes, then inspect `git diff`."
        }
    };
    let rule_flag = format!("--rule '{}'", h.rule_id.replace('\'', "'\\''"));
    json!({
        "edit_order": "bottom_up",
        "safety_note": apply_warning,
        "native_editor": format!(
            "Read targets with `{}`, then apply edits in descending line order (`lines_desc`) via your editor's multi-edit tool before running `{}`.",
            first_inspect, h.verify_cmd
        ),
        "posix_shell": format!(
            "unsloppy plan --script shell {rule_flag} > unsloppy_batch_fix.sh && sh unsloppy_batch_fix.sh --inspect  # targets: {files_joined}"
        ),
        "node_bun": format!(
            "unsloppy plan --script node {rule_flag} > unsloppy_batch_fix.mjs && node unsloppy_batch_fix.mjs --diff  # add --apply for safe mechanical edits"
        ),
        "python": format!(
            "unsloppy plan --script python {rule_flag} > unsloppy_batch_fix.py && python3 unsloppy_batch_fix.py --diff  # add --apply for safe mechanical edits"
        ),
        "swarm_prompt": format!(
            "unsloppy plan --script prompt {rule_flag}"
        ),
    })
}

/// Builds batch-editing hints grouped by rule ID (errors first, highest count first).
#[must_use]
pub(crate) fn build_batch_hints(findings: &[Finding]) -> Vec<BatchEditHint> {
    let mut grouped: BTreeMap<&str, RuleAcc<'_>> = BTreeMap::new();
    for f in findings {
        let (prio, rank, reason) = finding_priority(f);
        let entry = grouped
            .entry(f.rule_id.as_str())
            .or_insert_with(|| RuleAcc {
                lang: f.lang,
                severity: f.severity,
                priority: prio,
                priority_rank: rank,
                priority_reason: reason,
                count: 0,
                fix: f.fix.as_str(),
                by_file: BTreeMap::new(),
            });
        if rank < entry.priority_rank {
            entry.priority = prio;
            entry.priority_rank = rank;
            entry.priority_reason = reason;
        }
        if f.severity == Severity::Error {
            entry.severity = Severity::Error;
        }
        entry.count += 1;
        entry
            .by_file
            .entry(f.file.as_str())
            .or_default()
            .insert(f.line);
    }

    let mut hints: Vec<BatchEditHint> = grouped
        .into_iter()
        .map(|(rule_id, acc)| {
            let file_count = acc.by_file.len();
            let strategy = if file_count >= 2 {
                "multi-file-batch-script"
            } else if acc.count >= 2 {
                "single-file-multi-edit"
            } else {
                "targeted-edit"
            };
            let patch_kind = classify_patch_kind(rule_id);
            let action = classify_wave_action(rule_id, patch_kind, file_count, acc.count);
            let parallel_safe = patch_kind != "structural-split";
            let targets: Vec<RuleFileTarget> = acc
                .by_file
                .into_iter()
                .map(|(file, lines_set)| {
                    let lines: Vec<usize> = lines_set.into_iter().collect();
                    let mut lines_desc = lines.clone();
                    lines_desc.reverse();
                    let inspect_cmd = build_inspect_cmd(file, &lines);
                    RuleFileTarget {
                        file: file.to_string(),
                        lines,
                        lines_desc,
                        inspect_cmd,
                    }
                })
                .collect();
            BatchEditHint {
                rule_id: rule_id.to_string(),
                lang: acc.lang,
                severity: acc.severity,
                priority: acc.priority,
                priority_rank: acc.priority_rank,
                priority_reason: acc.priority_reason,
                count: acc.count,
                strategy,
                action,
                patch_kind,
                parallel_safe,
                fix: acc.fix.to_string(),
                targets,
                verify_cmd: lang_verify_cmd(acc.lang),
            }
        })
        .collect();

    hints.sort_by(|a, b| {
        a.priority_rank
            .cmp(&b.priority_rank)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
    hints
}

/// Serializes `by_file` summaries to JSON for CLI `--json` and MCP structured responses.
#[must_use]
pub(crate) fn file_summaries_to_json(rows: &[FileFindingSummary]) -> Value {
    Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "file": r.file,
                    "priority": r.priority,
                    "priority_rank": r.priority_rank,
                    "errors": r.errors,
                    "warnings": r.warnings,
                    "rules": r.rules,
                    "lines": r.lines,
                })
            })
            .collect(),
    )
}

/// Serializes `BatchEditHint` items to JSON for CLI `--json` and MCP structured responses.
#[must_use]
pub(crate) fn batch_hints_to_json(hints: &[BatchEditHint]) -> Value {
    Value::Array(
        hints
            .iter()
            .map(|h| {
                let targets: Vec<Value> = h
                    .targets
                    .iter()
                    .map(|t| {
                        json!({
                            "file": t.file,
                            "lines": t.lines,
                            "lines_desc": t.lines_desc,
                            "inspect_cmd": t.inspect_cmd,
                        })
                    })
                    .collect();
                json!({
                    "rule_id": h.rule_id,
                    "lang": h.lang.as_str(),
                    "severity": h.severity.as_str(),
                    "priority": h.priority,
                    "priority_rank": h.priority_rank,
                    "priority_reason": h.priority_reason,
                    "count": h.count,
                    "strategy": h.strategy,
                    "action": h.action,
                    "patch_kind": h.patch_kind,
                    "parallel_safe": h.parallel_safe,
                    "fix": h.fix,
                    "targets": targets,
                    "tool_recipes": tool_recipes_json(h),
                    "rule_verify_cmd": rule_verify_cmd(&h.rule_id),
                    "verify_cmd": h.verify_cmd,
                })
            })
            .collect(),
    )
}

/// Returns `(by_file_json, batch_hints_json)` for agent-oriented CLI and MCP triage.
#[must_use]
pub fn check_triage_json(findings: &[Finding]) -> (Value, Value) {
    (
        file_summaries_to_json(&summarize_by_file(findings)),
        batch_hints_to_json(&build_batch_hints(findings)),
    )
}

#[cfg(test)]
mod tests {
    use unsloppy_schema::types::Layer;

    use super::*;

    fn mk(rule_id: &str, file: &str, line: usize, severity: Severity) -> Finding {
        Finding {
            rule_id: rule_id.to_string(),
            lang: Lang::Rust,
            layer: Layer::StaticD0,
            severity,
            file: file.to_string(),
            line,
            what: "sample".to_string(),
            why: "reason".to_string(),
            fix: "replace with ?".to_string(),
            snippet: String::new(),
        }
    }

    #[test]
    fn groups_findings_into_file_summaries_and_batch_strategies() {
        let findings = vec![
            mk("RUST_UNWRAP_PROD", "src/a.rs", 10, Severity::Error),
            mk("RUST_UNWRAP_PROD", "src/a.rs", 25, Severity::Error),
            mk("RUST_UNWRAP_PROD", "src/b.rs", 4, Severity::Error),
            mk("CORE_TODO", "src/a.rs", 40, Severity::Warning),
            mk("CORE_TODO", "src/a.rs", 45, Severity::Warning),
        ];

        let by_file = summarize_by_file(&findings);
        assert_eq!(by_file.len(), 2);
        assert_eq!(by_file[0].file, "src/a.rs");
        assert_eq!(by_file[0].errors, 2);
        assert_eq!(by_file[0].warnings, 2);

        let hints = build_batch_hints(&findings);
        assert_eq!(hints.len(), 2);
        assert_eq!(hints[0].rule_id, "RUST_UNWRAP_PROD");
        assert_eq!(hints[0].strategy, "multi-file-batch-script");
        assert_eq!(hints[0].patch_kind, "contextual-refactor");
        assert!(hints[0].parallel_safe);
        assert_eq!(hints[0].targets[0].lines, vec![10, 25]);
        assert_eq!(hints[0].targets[0].lines_desc, vec![25, 10]);
        assert!(hints[0].targets[0].inspect_cmd.contains("8,12p;23,27p"));
        assert!(hints[0].verify_cmd.contains("cargo check"));

        assert_eq!(hints[1].rule_id, "CORE_TODO");
        assert_eq!(hints[1].strategy, "single-file-multi-edit");
        assert_eq!(hints[1].patch_kind, "mechanical-replace");
    }

    #[test]
    fn classifies_structural_splits_and_emits_multi_tool_recipes() {
        let findings = vec![mk(
            "RUST_FILE_TOO_LONG",
            "src/big.rs",
            512,
            Severity::Warning,
        )];
        let (by_file_json, hints_json) = check_triage_json(&findings);
        assert_eq!(by_file_json.as_array().map(Vec::len), Some(1));
        let h = &hints_json[0];
        assert_eq!(h["strategy"], "targeted-edit");
        assert_eq!(h["patch_kind"], "structural-split");
        assert_eq!(h["parallel_safe"], false);
        assert_eq!(h["tool_recipes"]["edit_order"], "bottom_up");
        assert!(h["tool_recipes"]["posix_shell"].as_str().is_some());
        assert!(h["tool_recipes"]["node_bun"].as_str().is_some());
        assert!(h["tool_recipes"]["native_editor"].as_str().is_some());
        assert!(h["tool_recipes"]["python"].as_str().is_some());
    }

    #[test]
    fn orders_findings_by_priority_p0_through_p3() {
        let findings = vec![
            mk("CORE_TODO", "src/z.rs", 1, Severity::Warning),
            mk("RUST_FILE_TOO_LONG", "src/m.rs", 510, Severity::Warning),
            mk("RUST_UNWRAP_PROD", "src/b.rs", 12, Severity::Error),
            mk("SEC_SHELL_INJECTION", "src/a.rs", 9, Severity::Error),
        ];
        let hints = build_batch_hints(&findings);
        let order: Vec<(&str, &str)> = hints
            .iter()
            .map(|h| (h.rule_id.as_str(), h.priority))
            .collect();
        assert_eq!(
            order,
            vec![
                ("SEC_SHELL_INJECTION", "P0"),
                ("RUST_UNWRAP_PROD", "P1"),
                ("RUST_FILE_TOO_LONG", "P2"),
                ("CORE_TODO", "P3"),
            ]
        );
    }

    #[test]
    fn handles_empty_findings_cleanly() {
        let (by_file, hints) = check_triage_json(&[]);
        assert_eq!(by_file, json!([]));
        assert_eq!(hints, json!([]));
    }
}
