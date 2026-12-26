//! MCP tool execution handlers backed by typed `params::*` structs and core crates.

use std::fs;
use std::path::{Path, PathBuf};

use ai_harness::review_packet::build_copy_review_packet;
use ai_harness::sync::{SyncMode, sync_harnesses};
use core_contract::types::{Lang, OutputFormat, Phase, Severity, Status};
use core_receipt::batch_hints::check_triage_json;
use core_receipt::builder::{receipt_from_json, receipt_to_json};
use core_receipt::concurrency::build_concurrency_plan_json;
use core_receipt::diff::{diff_receipts, diff_to_json};
use core_receipt::organize::{
    FalsePositiveFilter, FindingFilter, GroupBy, build_facets_summary_json, build_organized_json,
};
use core_receipt::render::{
    render_check_with_options, render_diff_human, render_gate_human, render_receipt_human,
};
use core_receipt::render_opts::{
    RenderOptions, Verbosity, finding_to_json, parse_output_format, shape_top_level_json,
};
use core_runner::pack::{LanguagePack, ProbeLevel, doctor_checks_to_json, render_doctor_human};
use core_runner::runner::{CheckOptions, GateOptions, ScanScope, run_check, run_doctor, run_gate};
use core_runner::selftest::{SelftestKeepMode, run_selftest};
use pack_rust::crate_context::{build_crate_context, inspect_crate_surface, write_crate_context};
use pack_rust::deps::analyze_cargo_lock;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::params::{
    AiSyncParams, BatchScriptParams, CheckParams, CrateContextParams, CwdParams, GateParams,
    HooksInstallParams, InitParams, InspectParams, RulesParams, SelftestParams, TimingsParams,
};
pub use crate::tools_extra::ToolCallResult;
use crate::tools_extra::{
    run_batch_script_tool, run_dsm_tool, run_hooks_install_tool, run_init_tool, run_rules_tool,
    run_timings_tool,
};

const DEFAULT_MAX_FINDINGS: usize = 50;

/// Executes an `unsloppy_*` MCP tool call by name using the same typed `params::*` structs
/// advertised via `rmcp` `#[tool_router]`.
#[must_use]
pub fn execute_tool(
    name: &str,
    args: Option<&Map<String, Value>>,
    packs: &[&dyn LanguagePack],
    cli_helps: &[(String, String)],
) -> ToolCallResult {
    match name {
        "unsloppy_doctor" => match parse_params::<CwdParams>(args) {
            Ok(p) => run_doctor_tool(&cwd_path(p.cwd.as_deref()), packs),
            Err(msg) => err_result(msg),
        },
        "unsloppy_check" => match parse_params::<CheckParams>(args) {
            Ok(p) => run_check_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(msg) => err_result(msg),
        },
        "unsloppy_gate" => match parse_params::<GateParams>(args) {
            Ok(p) => run_gate_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(msg) => err_result(msg),
        },
        "unsloppy_inspect" => match parse_params::<InspectParams>(args) {
            Ok(p) => run_inspect_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(msg) => err_result(msg),
        },
        "unsloppy_waive" => waive_blocked_result(),
        "unsloppy_deps" => match parse_params::<CwdParams>(args) {
            Ok(p) => run_deps_tool(&cwd_path(p.cwd.as_deref())),
            Err(msg) => err_result(msg),
        },
        "unsloppy_ai_sync" => match parse_params::<AiSyncParams>(args) {
            Ok(p) => run_ai_sync_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(msg) => err_result(msg),
        },
        "unsloppy_review_copy" => run_review_copy_tool(packs, cli_helps),
        "unsloppy_selftest" => match parse_params::<SelftestParams>(args) {
            Ok(p) => run_selftest_tool(p, packs),
            Err(msg) => err_result(msg),
        },
        "unsloppy_crate_context" => match parse_params::<CrateContextParams>(args) {
            Ok(p) => run_crate_context_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(msg) => err_result(msg),
        },
        "unsloppy_dsm" => match parse_params::<CwdParams>(args) {
            Ok(p) => run_dsm_tool(&cwd_path(p.cwd.as_deref())),
            Err(msg) => err_result(msg),
        },
        "unsloppy_timings" => match parse_params::<TimingsParams>(args) {
            Ok(p) => run_timings_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(msg) => err_result(msg),
        },
        "unsloppy_rules" => match parse_params::<RulesParams>(args) {
            Ok(p) => run_rules_tool(p, packs),
            Err(msg) => err_result(msg),
        },
        "unsloppy_init" => match parse_params::<InitParams>(args) {
            Ok(p) => run_init_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(msg) => err_result(msg),
        },
        "unsloppy_hooks_install" => match parse_params::<HooksInstallParams>(args) {
            Ok(p) => run_hooks_install_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(msg) => err_result(msg),
        },
        "unsloppy_batch_script" => match parse_params::<BatchScriptParams>(args) {
            Ok(p) => run_batch_script_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(msg) => err_result(msg),
        },
        other => ToolCallResult {
            text: format!("Unknown MCP tool '{other}'. Call `tools/list` to inspect valid tools."),
            is_error: true,
            structured: None,
        },
    }
}

pub(crate) fn waive_blocked_result() -> ToolCallResult {
    ToolCallResult {
        text: "Waivers are a human-only governance decision and cannot be recorded via MCP. Ask the operator to review the finding and run `unsloppy waive <RULE_ID> --reason \"<invariant>\"` in the CLI.".to_string(),
        is_error: true,
        structured: None,
    }
}

pub(crate) fn cwd_path(raw: Option<&str>) -> PathBuf {
    raw.filter(|s| !s.trim().is_empty())
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
}

fn parse_params<T: DeserializeOwned + Default>(
    args: Option<&Map<String, Value>>,
) -> Result<T, String> {
    let Some(map) = args else {
        return Ok(T::default());
    };
    serde_json::from_value(Value::Object(map.clone()))
        .map_err(|err| format!("Invalid MCP tool parameters: {err}"))
}

pub(crate) fn run_doctor_tool(root: &Path, packs: &[&dyn LanguagePack]) -> ToolCallResult {
    let checks = run_doctor(root, packs);
    let blocking = checks.iter().any(|c| c.level == ProbeLevel::Blocking);
    ToolCallResult {
        text: render_doctor_human(&checks),
        is_error: blocking,
        structured: Some(doctor_checks_to_json(&checks)),
    }
}

pub(crate) fn run_check_tool(
    root: &Path,
    params: CheckParams,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let lang = match parse_opt_lang(params.lang.as_deref()) {
        Ok(l) => l,
        Err(msg) => return err_result(msg),
    };
    let (filter, render, format) = match resolve_check_query(&params) {
        Ok(q) => q,
        Err(msg) => return err_result(msg),
    };
    let max_findings = params.max_findings.unwrap_or(DEFAULT_MAX_FINDINGS);

    let mut opts = CheckOptions::default_now();
    opts.scope = if params.changed {
        ScanScope::ChangedOnly
    } else {
        ScanScope::FullRepo
    };
    opts.lang_filter = lang;

    match run_check(root, &opts, packs) {
        Ok(mut rep) => {
            if !filter.is_empty() {
                rep.findings.retain(|f| filter.matches(f));
                rep.summary.errors = rep
                    .findings
                    .iter()
                    .filter(|f| f.severity == Severity::Error)
                    .count();
                rep.summary.warnings = rep.findings.len().saturating_sub(rep.summary.errors);
            }
            let failed = rep.summary.errors > 0 || (params.strict && rep.summary.warnings > 0);
            let total_findings = rep.findings.len();
            let shown_slice = if params.summary_only {
                &rep.findings[..0]
            } else {
                &rep.findings[..max_findings.min(total_findings)]
            };
            let truncated = !params.summary_only && total_findings > shown_slice.len();

            let mut text = if params.summary_only {
                format!(
                    "Summary: {}E {}W {} waived {} files score:{}/100 {}ms",
                    rep.summary.errors,
                    rep.summary.warnings,
                    rep.summary.waived_count,
                    rep.summary.files_scanned,
                    rep.summary.score,
                    rep.summary.duration_ms
                )
            } else {
                render_check_with_options(shown_slice, &rep.summary, format, &render)
            };
            if truncated {
                text.push_str(&format!(
                    "\n[truncated: {}/{} findings; filter or raise `max_findings`]",
                    shown_slice.len(),
                    total_findings
                ));
            }

            let finding_vals: Vec<Value> = shown_slice
                .iter()
                .map(|f| finding_to_json(f, &render))
                .collect();
            let (by_file_json, batch_hints_json) = check_triage_json(&rep.findings);
            let raw_structured = json!({
                "files_scanned": rep.summary.files_scanned,
                "errors": rep.summary.errors,
                "warnings": rep.summary.warnings,
                "waived_count": rep.summary.waived_count,
                "score": rep.summary.score,
                "total_findings": total_findings,
                "shown_findings": shown_slice.len(),
                "truncated": truncated,
                "verbosity": render.verbosity.as_str(),
                "facets": build_facets_summary_json(&rep.findings),
                "organized": build_organized_json(&rep.findings, render.group_by),
                "by_file": by_file_json,
                "batch_hints": batch_hints_json,
                "concurrency_plan": build_concurrency_plan_json(&rep.findings),
                "findings": finding_vals,
            });

            ToolCallResult {
                text,
                is_error: failed,
                structured: Some(shape_top_level_json(raw_structured, &render)),
            }
        }
        Err(err) => err_result(format!("Check failed: {err}")),
    }
}

fn resolve_check_query(
    p: &CheckParams,
) -> Result<(FindingFilter, RenderOptions, OutputFormat), String> {
    let group_by = match p.group_by.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => GroupBy::parse(raw).ok_or_else(|| {
            format!(
                "Unknown `group_by` value '{raw}'. Supported: type, file, directory, workspace, tool, severity, language, complexity, stage, certainty, false-positive, priority, rule."
            )
        })?,
        None => GroupBy::File,
    };
    let verbosity = match p.verbosity.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => Verbosity::parse(raw).ok_or_else(|| {
            format!("Unknown `verbosity` value '{raw}'. Supported: quiet, normal, verbose.")
        })?,
        None => Verbosity::Normal,
    };
    let severity = match p.severity.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "error" | "err" => Some(Severity::Error),
            "warning" | "warn" => Some(Severity::Warning),
            _ => {
                return Err(format!(
                    "Unknown `severity` value '{raw}'. Supported: error, warning."
                ));
            }
        },
        None => None,
    };
    let false_positives = match p
        .false_positives
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(raw) => FalsePositiveFilter::parse(raw).ok_or_else(|| {
            format!("Unknown `false_positives` value '{raw}'. Supported: include, only, exclude.")
        })?,
        None => FalsePositiveFilter::Include,
    };
    let format = match p.format.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => parse_output_format(raw).ok_or_else(|| {
            format!(
                "Unknown `format` value '{raw}'. Supported: human, json, jsonl, md, tsv, compact, sarif, github."
            )
        })?,
        None => OutputFormat::Human,
    };
    let clean = |v: &Option<String>| {
        v.as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    };
    let filter = FindingFilter {
        rule: clean(&p.rule).map(|s| s.to_ascii_uppercase()),
        file: clean(&p.file),
        directory: clean(&p.directory),
        workspace: clean(&p.workspace),
        tool: clean(&p.tool),
        severity,
        finding_type: clean(&p.finding_type),
        complexity: clean(&p.complexity),
        stage: clean(&p.stage),
        certainty: clean(&p.certainty),
        false_positives,
    };
    let render = RenderOptions {
        group_by,
        verbosity,
        fields: p.fields.clone(),
        sections: p.sections.clone(),
    };
    Ok((filter, render, format))
}

pub(crate) fn run_gate_tool(
    root: &Path,
    params: GateParams,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let phase = match params.phase.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match Phase::parse(raw) {
            Some(Phase::Init) | None => {
                return err_result(format!(
                    "Unknown or unsupported phase '{raw}' for `unsloppy_gate`. Expected: pre-commit, post-build, or pre-pr. (Use `unsloppy_doctor` for toolchain diagnostics.)"
                ));
            }
            Some(p) => p,
        },
        None => Phase::PostBuild,
    };
    let lang = match parse_opt_lang(params.lang.as_deref()) {
        Ok(l) => l,
        Err(msg) => return err_result(msg),
    };
    let mut opts = GateOptions::default_now(phase);
    opts.lang_filter = lang;
    opts.with_steps = params.with;
    opts.receipt_path = params.receipt.filter(|s| !s.trim().is_empty());
    match run_gate(root, opts, packs) {
        Ok(rep) => {
            let failed = rep.receipt.status == Status::Fail
                || (params.strict && rep.receipt.status == Status::Degraded)
                || (params.strict && rep.receipt.audit.warnings > 0);
            let receipt_json = match receipt_to_json(&rep.receipt) {
                Ok(s) => s,
                Err(err) => return err_result(format!("Gate failed: {err}")),
            };
            let mut body = render_gate_human(&rep.steps, &rep.receipt);
            body.push_str("\n---\n");
            body.push_str(&receipt_json);
            ToolCallResult {
                text: body,
                is_error: failed,
                structured: serde_json::from_str(&receipt_json).ok(),
            }
        }
        Err(err) => err_result(format!("Gate failed: {err}")),
    }
}

pub(crate) fn run_inspect_tool(root: &Path, params: InspectParams) -> ToolCallResult {
    let base = params.base.as_deref().filter(|s| !s.trim().is_empty());
    let head = params.head.as_deref().filter(|s| !s.trim().is_empty());
    match (base, head) {
        (Some(b), Some(h)) => {
            let base_raw = match fs::read_to_string(root.join(b)) {
                Ok(s) => s,
                Err(err) => {
                    return err_result(format!(
                        "Could not read base receipt '{b}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
                    ));
                }
            };
            let head_raw = match fs::read_to_string(root.join(h)) {
                Ok(s) => s,
                Err(err) => {
                    return err_result(format!(
                        "Could not read head receipt '{h}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
                    ));
                }
            };
            match (receipt_from_json(&base_raw), receipt_from_json(&head_raw)) {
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
                (Err(e), _) | (_, Err(e)) => err_result(format!(
                    "Malformed receipt JSON: {e} Generate a valid receipt first with `unsloppy_gate` (`receipt` parameter)."
                )),
            }
        }
        (Some(_), None) | (None, Some(_)) => err_result(
            "Both `base` and `head` receipt paths are required to diff receipts; omit both to inspect a single `receipt`."
                .to_string(),
        ),
        (None, None) => {
            let resolved_rel = params
                .receipt
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if root.join(".unsloppy/receipt.json").is_file()
                        || !root.join(".deslop/receipt.json").is_file()
                    {
                        ".unsloppy/receipt.json".to_string()
                    } else {
                        ".deslop/receipt.json".to_string()
                    }
                });
            let rel = resolved_rel.as_str();
            match fs::read_to_string(root.join(rel)).and_then(|s| {
                receipt_from_json(&s)
                    .map(|r| (r, s))
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            }) {
                Ok((rec, raw)) => {
                    let mut structured = Map::new();
                    structured.insert("mode".to_string(), json!("single"));
                    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                        structured.insert("receipt".to_string(), parsed);
                    }
                    ToolCallResult {
                        text: render_receipt_human(&rec),
                        is_error: false,
                        structured: Some(Value::Object(structured)),
                    }
                }
                Err(err) => err_result(format!(
                    "Could not inspect receipt '{rel}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
                )),
            }
        }
    }
}

pub(crate) fn run_deps_tool(root: &Path) -> ToolCallResult {
    match analyze_cargo_lock(root) {
        Ok(rep) => {
            let val = rep.into_json_value();
            ToolCallResult {
                text: format!("{val:#}\n"),
                is_error: false,
                structured: Some(val),
            }
        }
        Err(err) => err_result(err),
    }
}

pub(crate) fn run_ai_sync_tool(root: &Path, params: AiSyncParams) -> ToolCallResult {
    let mode = if params.check {
        SyncMode::Check
    } else {
        SyncMode::Write
    };
    match sync_harnesses(root, mode) {
        Ok(rep) => {
            let drift_note = if rep.drifted.is_empty() {
                String::new()
            } else {
                format!(
                    "\nDrifted files: {}. Re-run `unsloppy_ai_sync` with `check: false` to regenerate them.",
                    rep.drifted.join(", ")
                )
            };
            let text = format!(
                "in_sync={}, total={}, written={}, drifted={}, unchanged={}{drift_note}",
                rep.in_sync,
                rep.total_files,
                rep.written.len(),
                rep.drifted.len(),
                rep.unchanged
            );
            ToolCallResult {
                text,
                is_error: !rep.in_sync,
                structured: Some(rep.to_json_value()),
            }
        }
        Err(err) => err_result(err),
    }
}

pub(crate) fn run_review_copy_tool(
    packs: &[&dyn LanguagePack],
    cli_helps: &[(String, String)],
) -> ToolCallResult {
    let mut rule_sets = Vec::with_capacity(1 + packs.len());
    rule_sets.push(core_scanner::rules::CORE_RULES);
    for pack in packs {
        rule_sets.push(pack.rules());
    }
    let packet = build_copy_review_packet(cli_helps, &rule_sets);
    ToolCallResult {
        text: packet.clone(),
        is_error: false,
        structured: Some(json!({ "packet_markdown": packet })),
    }
}

pub(crate) fn run_selftest_tool(
    params: SelftestParams,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let keep = if params.keep {
        SelftestKeepMode::Keep
    } else {
        SelftestKeepMode::Cleanup
    };
    let rep = run_selftest(packs, keep);
    ToolCallResult {
        text: rep.render_human(),
        is_error: !rep.passed,
        structured: Some(rep.to_json_value()),
    }
}

pub(crate) fn run_crate_context_tool(root: &Path, params: CrateContextParams) -> ToolCallResult {
    if let Some(crate_name) = params
        .crate_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        return match inspect_crate_surface(root, crate_name) {
            Ok(api) => ToolCallResult {
                text: api.render_markdown(),
                is_error: false,
                structured: Some(api.to_json_value()),
            },
            Err(err) => err_result(err),
        };
    }

    let res = if params.write {
        write_crate_context(root).map(|(rep, p)| (rep, Some(p)))
    } else {
        build_crate_context(root).map(|rep| (rep, None))
    };
    match res {
        Ok((rep, written_path)) => {
            let structured = rep.to_json_value(written_path.as_deref());
            ToolCallResult {
                text: rep.markdown,
                is_error: false,
                structured: Some(structured),
            }
        }
        Err(err) => err_result(err),
    }
}

fn err_result(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}

fn parse_opt_lang(raw: Option<&str>) -> Result<Option<Lang>, String> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    Lang::parse(raw).map(Some).ok_or_else(|| {
        format!("Unknown language '{raw}' for `lang`. Supported: rust, go, typescript, ts, wire.")
    })
}
