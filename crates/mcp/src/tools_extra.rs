//! Extended MCP tool handlers (`unsloppy_dsm`, `unsloppy_timings`, `unsloppy_rules`, `unsloppy_init`,
//! `unsloppy_hooks_install`, and `unsloppy_batch_script`) plus the shared `ToolCallResult` response type.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Map, Value, json};
use unsloppy_engine::pack::LanguagePack;
use unsloppy_engine::runner::{
    ApplyMode, CheckOptions, CheckReport, ScanScope, run_check, run_init,
};
use unsloppy_harnesses::hooks::{HookMode, HookProvider, install_hooks};
use unsloppy_lang_rust::deps::{CargoDepsReport, parse_cargo_lock_text};
use unsloppy_lang_rust::timings::{
    TimingsReport, analyze_build_timings, parse_unit_data_from_html,
};
use unsloppy_report::batch_hints::check_triage_json;
use unsloppy_report::batch_script::{
    BatchScriptFalsePositives, BatchScriptFormat, BatchScriptOptions, BatchScriptScope,
    generate_batch_script,
};
use unsloppy_report::builder::receipt_from_json;
use unsloppy_report::concurrency::build_concurrency_plan_json;
use unsloppy_report::diff::{diff_receipts, diff_to_json};
use unsloppy_report::organize::{build_facets_summary_json, build_organized_json};
use unsloppy_report::render::{render_diff_human, render_receipt_human};
use unsloppy_report::render_opts::{RenderOptions, finding_to_json, shape_top_level_json};
use unsloppy_scan::dsm::{build_dsm, load_workspace_graph};
use unsloppy_scan::rules::CORE_RULES;
use unsloppy_schema::config::load_repo_config;
use unsloppy_schema::types::{Finding, Lang, RuleSpec};

use crate::params::{
    BatchScriptParams, HooksInstallParams, InitParams, RulesParams, TimingsParams,
};

/// Normalized result returned to MCP clients.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallResult {
    /// Human or JSON payload delivered inside `content[0].text`.
    pub text: String,
    /// True when verification failed, arguments were invalid, or command execution failed.
    pub is_error: bool,
    /// Optional machine-readable `structuredContent` matching tool `outputSchema`.
    pub structured: Option<Value>,
}

impl ToolCallResult {
    /// Converts this result into an `rmcp` [`CallToolResult`].
    #[must_use]
    pub fn into_call_tool_result(self) -> CallToolResult {
        let mut call_res = if self.is_error {
            CallToolResult::error(vec![ContentBlock::text(self.text)])
        } else {
            CallToolResult::success(vec![ContentBlock::text(self.text)])
        };
        call_res.structured_content = self.structured;
        call_res
    }
}

pub(crate) fn run_dsm_tool(root: &Path) -> ToolCallResult {
    let cfg = match load_repo_config(root) {
        Ok(c) => c,
        Err(err) => return err_out(format!("DSM check failed: {err}")),
    };
    let graph = load_workspace_graph(root);
    let rep = build_dsm(&graph, &cfg.crate_order, &cfg.layer_order);
    let clean = rep.upper_violations.is_empty();
    let structured = rep.to_json_value();
    ToolCallResult {
        text: rep.render_human(),
        is_error: !clean,
        structured: Some(structured),
    }
}

pub(crate) fn parse_and_render_inspect_diff(base_raw: &str, head_raw: &str) -> ToolCallResult {
    match (receipt_from_json(base_raw), receipt_from_json(head_raw)) {
        (Ok(br), Ok(hr)) => {
            let d = diff_receipts(&br, &hr);
            let dj = diff_to_json(&d);
            let mut structured = Map::new();
            structured.insert("mode".to_string(), json!("diff"));
            structured.insert("regressed".to_string(), json!(d.regressed));
            if let Ok(parsed) = serde_json::from_str::<Value>(&dj) {
                structured.insert("diff".to_string(), parsed);
            }
            ToolCallResult {
                text: format!("{}\n{dj}", render_diff_human(&d)),
                is_error: d.regressed,
                structured: Some(Value::Object(structured)),
            }
        }
        (Err(e), _) | (_, Err(e)) => err_out(format!(
            "Malformed receipt JSON: {e} Generate a valid receipt first with `unsloppy_gate` (`receipt` parameter)."
        )),
    }
}

pub(crate) fn parse_and_render_inspect_single(rel: &str, raw: &str) -> ToolCallResult {
    match receipt_from_json(raw) {
        Ok(rec) => {
            let mut structured = Map::new();
            structured.insert("mode".to_string(), json!("single"));
            if let Ok(parsed) = serde_json::from_str::<Value>(raw) {
                structured.insert("receipt".to_string(), parsed);
            }
            ToolCallResult {
                text: render_receipt_human(&rec),
                is_error: false,
                structured: Some(Value::Object(structured)),
            }
        }
        Err(err) => err_out(format!(
            "Could not inspect receipt '{rel}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
        )),
    }
}

pub(crate) fn render_deps_report(rep: CargoDepsReport) -> ToolCallResult {
    let val = rep.into_json_value();
    ToolCallResult {
        text: format!("{val:#}\n"),
        is_error: false,
        structured: Some(val),
    }
}

pub(crate) fn render_timings_report(rep: TimingsReport) -> ToolCallResult {
    let text = rep.render_human();
    let structured = rep.into_json_value();
    ToolCallResult {
        text,
        is_error: false,
        structured: Some(structured),
    }
}

pub(crate) fn parse_and_render_timings(
    html_path: &Path,
    html_raw: &str,
    lock_raw: Option<&str>,
) -> ToolCallResult {
    let duplicate_names: BTreeSet<String> = lock_raw.map_or_default(|raw| {
        parse_cargo_lock_text(raw)
            .duplicate_crates
            .into_keys()
            .collect()
    });
    match parse_unit_data_from_html(html_raw, &duplicate_names) {
        Ok(mut units) => {
            units.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
            units.truncate(15);
            render_timings_report(TimingsReport {
                source_file: html_path.display().to_string(),
                slowest_units: units,
            })
        }
        Err(err) => err_out(format!("Timings analysis failed: {err}")),
    }
}

pub(crate) fn run_timings_tool(root: &Path, params: &TimingsParams) -> ToolCallResult {
    let file = params
        .file
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    match analyze_build_timings(root, file) {
        Ok(rep) => render_timings_report(rep),
        Err(err) => err_out(format!("Timings analysis failed: {err}")),
    }
}

pub(crate) fn run_rules_tool(params: &RulesParams, packs: &[&dyn LanguagePack]) -> ToolCallResult {
    let lang_filter = match params.lang.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match Lang::parse(raw) {
            Some(l) => Some(l),
            None => {
                return err_out(format!(
                    "Unknown language '{raw}' for `lang`. Supported: rust, go, typescript, ts, wire, agnostic."
                ));
            }
        },
        None => None,
    };
    let query = params
        .query
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut all_rules: Vec<&RuleSpec> = Vec::new();
    all_rules.extend(CORE_RULES.iter());
    for pack in packs {
        all_rules.extend(pack.rules().iter());
    }

    let matched: Vec<_> = all_rules
        .into_iter()
        .filter(|r| lang_filter.is_none_or(|l| r.lang == l))
        .filter(|r| {
            query.as_ref().is_none_or(|q| {
                r.id.to_ascii_lowercase().contains(q)
                    || r.summary.to_ascii_lowercase().contains(q)
                    || r.why.to_ascii_lowercase().contains(q)
                    || r.fix.to_ascii_lowercase().contains(q)
            })
        })
        .collect();

    let mut text = format!("Matched {} deterministic rule(s):\n", matched.len());
    let mut rows = Vec::with_capacity(matched.len());
    for r in &matched {
        let _ = writeln!(
            text,
            "- {} [{} / {}]: {}\n  Why: {}\n  Fix: {}",
            r.id,
            r.lang.as_str(),
            r.default_severity.as_str(),
            r.summary,
            r.why,
            r.fix
        );
        rows.push(json!({
            "id": r.id,
            "lang": r.lang.as_str(),
            "layer": r.layer.as_str(),
            "severity": r.default_severity.as_str(),
            "summary": r.summary,
            "why": r.why,
            "fix": r.fix,
        }));
    }

    ToolCallResult {
        text,
        is_error: false,
        structured: Some(json!({
            "total": rows.len(),
            "rules": rows,
        })),
    }
}

pub(crate) fn run_init_tool(
    root: &Path,
    params: &InitParams,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let mode = if params.apply {
        ApplyMode::Apply
    } else {
        ApplyMode::DryRun
    };
    match run_init(root, mode, packs) {
        Ok(actions) => {
            let mut text = if params.apply {
                "=== Init Applied ===\n".to_string()
            } else {
                "=== Init Plan (dry-run; pass `apply: true` to write files) ===\n".to_string()
            };
            let rows: Vec<Value> = actions
                .iter()
                .map(|a| {
                    let _ = writeln!(
                        text,
                        "  [{:<6}] {:<30} — {}",
                        a.disposition, a.rel_path, a.purpose
                    );
                    json!({
                        "path": a.rel_path,
                        "disposition": a.disposition,
                        "purpose": a.purpose,
                    })
                })
                .collect();
            ToolCallResult {
                text,
                is_error: false,
                structured: Some(json!({
                    "mode": if params.apply { "apply" } else { "dry-run" },
                    "actions": rows,
                })),
            }
        }
        Err(err) => err_out(format!("Init failed: {err}")),
    }
}

pub(crate) fn run_hooks_install_tool(root: &Path, params: &HooksInstallParams) -> ToolCallResult {
    let raw_provider = params
        .provider
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("all");
    let Some(provider) = HookProvider::parse(raw_provider) else {
        return err_out(format!(
            "Unknown hook provider '{raw_provider}'. Supported: claude, codex, cursor, antigravity, git, all."
        ));
    };
    let mode = if params.apply {
        HookMode::Apply
    } else {
        HookMode::DryRun
    };
    match install_hooks(root, provider, mode) {
        Ok(rep) => ToolCallResult {
            text: rep.render_human(),
            is_error: false,
            structured: Some(rep.to_json_value()),
        },
        Err(err) => err_out(format!("Hook installation failed: {err}")),
    }
}

pub(crate) fn run_batch_script_tool(
    root: &Path,
    params: BatchScriptParams,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let lang_filter = match params.lang.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match Lang::parse(raw) {
            Some(l) => Some(l),
            None => {
                return err_out(format!(
                    "Unknown language '{raw}' for `lang`. Supported: rust, go, typescript, ts, wire."
                ));
            }
        },
        None => None,
    };
    let format = match params.format.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match BatchScriptFormat::parse(raw) {
            Some(f) => f,
            None => {
                return err_out(format!(
                    "Unknown script format '{raw}'. Supported: python, node, shell, prompt."
                ));
            }
        },
        None => BatchScriptFormat::Python,
    };
    let scope = match params.scope.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match BatchScriptScope::parse(raw) {
            Some(s) => s,
            None => {
                return err_out(format!(
                    "Unknown script scope '{raw}'. Supported: all, mechanical-only, blockers-only."
                ));
            }
        },
        None => BatchScriptScope::All,
    };

    let mut check_opts = CheckOptions::default_now();
    check_opts.scope = if params.changed {
        ScanScope::ChangedOnly
    } else {
        ScanScope::FullRepo
    };
    check_opts.lang_filter = lang_filter;

    let report = match run_check(root, &check_opts, packs) {
        Ok(rep) => rep,
        Err(err) => return err_out(format!("Batch script check failed: {err}")),
    };

    let max_lines = load_repo_config(root).map_or(450, |c| c.max_prod_file_lines);
    let mut script_opts = BatchScriptOptions::new(format)
        .scope(scope)
        .false_positives(if params.include_false_positives {
            BatchScriptFalsePositives::Include
        } else {
            BatchScriptFalsePositives::Exclude
        })
        .rules(params.rules)
        .max_file_lines(max_lines);
    if let Some(cmd) = params.verify_cmd.filter(|s| !s.trim().is_empty()) {
        script_opts = script_opts.verify_cmd(cmd);
    }

    let generated = generate_batch_script(&report.findings, &script_opts);
    let structured = generated.to_json_value();
    ToolCallResult {
        text: generated.content,
        is_error: false,
        structured: Some(structured),
    }
}

/// Controls whether `unsloppy_check` emits lean or expanded triage sections in `structuredContent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckDetailMode {
    Lean,
    Detailed,
}

/// Inputs for building `unsloppy_check` structured JSON output.
pub(crate) struct CheckStructuredInput<'a> {
    pub(crate) report: &'a CheckReport,
    pub(crate) shown: &'a [Finding],
    pub(crate) truncated: bool,
    pub(crate) detail_mode: CheckDetailMode,
    pub(crate) hunks_only: bool,
    pub(crate) render: &'a RenderOptions,
}

/// Builds lean or detailed `structuredContent` for `unsloppy_check`.
#[must_use]
pub(crate) fn build_check_structured(input: &CheckStructuredInput<'_>) -> Value {
    let sections: BTreeSet<&str> = input.render.sections.iter().map(String::as_str).collect();
    let include =
        |key: &str| input.detail_mode == CheckDetailMode::Detailed || sections.contains(key);

    let finding_vals: Vec<Value> = input
        .shown
        .iter()
        .map(|f| finding_to_json(f, input.render))
        .collect();
    let need_triage =
        !input.report.findings.is_empty() || include("by_file") || include("batch_hints");
    let triage = need_triage.then(|| check_triage_json(&input.report.findings));
    let has_batch_hints = triage
        .as_ref()
        .is_some_and(|(_, hints)| hints.as_array().is_some_and(|arr| !arr.is_empty()));

    let mut next_actions = Vec::new();
    if input.report.summary.errors > 0 || input.report.summary.warnings > 0 {
        next_actions.push(
            "Fix reported findings bottom-up per file and re-run `unsloppy_check(changed=true, strict=true)`."
                .to_owned(),
        );
        if has_batch_hints {
            next_actions.push(
                "Call `unsloppy_batch_script` for multi-file mechanical cleanup waves.".to_owned(),
            );
        }
    } else {
        next_actions.push("Clean static audit; proceed to `unsloppy_gate` before PR.".to_owned());
    }

    let cs = input.report.cache_stats;
    let mut obj = Map::new();
    obj.insert(
        "files_scanned".to_owned(),
        json!(input.report.summary.files_scanned),
    );
    obj.insert("errors".to_owned(), json!(input.report.summary.errors));
    obj.insert("warnings".to_owned(), json!(input.report.summary.warnings));
    obj.insert(
        "waived_count".to_owned(),
        json!(input.report.summary.waived_count),
    );
    obj.insert("score".to_owned(), json!(input.report.summary.score));
    obj.insert(
        "duration_ms".to_owned(),
        json!(input.report.summary.duration_ms),
    );
    obj.insert(
        "total_findings".to_owned(),
        json!(input.report.findings.len()),
    );
    obj.insert("shown_findings".to_owned(), json!(input.shown.len()));
    obj.insert("truncated".to_owned(), json!(input.truncated));
    obj.insert(
        "verbosity".to_owned(),
        json!(input.render.verbosity.as_str()),
    );
    obj.insert(
        "cache_stats".to_owned(),
        json!({
            "enabled": cs.enabled,
            "file_hits": cs.file_hits,
            "file_misses": cs.file_misses,
        }),
    );
    if input.hunks_only || input.report.skipped_preexisting_findings > 0 {
        obj.insert(
            "skipped_preexisting_findings".to_owned(),
            json!(input.report.skipped_preexisting_findings),
        );
    }
    if include("facets") {
        obj.insert(
            "facets".to_owned(),
            build_facets_summary_json(&input.report.findings),
        );
    }
    if include("organized") {
        obj.insert(
            "organized".to_owned(),
            build_organized_json(&input.report.findings, input.render.group_by),
        );
    }
    if let Some((by_file_json, batch_hints_json)) = triage {
        if include("by_file") {
            obj.insert("by_file".to_owned(), by_file_json);
        }
        if include("batch_hints") {
            obj.insert("batch_hints".to_owned(), batch_hints_json);
        }
    }
    if include("concurrency_plan") {
        obj.insert(
            "concurrency_plan".to_owned(),
            build_concurrency_plan_json(&input.report.findings),
        );
    }
    obj.insert("findings".to_owned(), Value::Array(finding_vals));
    obj.insert("next_actions".to_owned(), json!(next_actions));

    shape_top_level_json(Value::Object(obj), input.render)
}

fn err_out(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}
