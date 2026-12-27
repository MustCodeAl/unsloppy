//! MCP tool execution handlers backed by typed `params::*` structs and core crates.

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use unsloppy_engine::pack::{LanguagePack, ProbeLevel, doctor_checks_to_json, render_doctor_human};
use unsloppy_engine::runner::{
    CheckOptions, GateOptions, ScanScope, run_check, run_doctor, run_gate,
};
use unsloppy_engine::selftest::{SelftestKeepMode, run_selftest};
use unsloppy_harnesses::review_packet::build_copy_review_packet;
use unsloppy_harnesses::sync::{SyncMode, sync_harnesses};
use unsloppy_lang_rust::crate_context::{
    build_crate_context, inspect_crate_surface, write_crate_context,
};
use unsloppy_lang_rust::deps::analyze_cargo_lock;
use unsloppy_report::batch_hints::check_triage_json;
use unsloppy_report::builder::receipt_to_json;
use unsloppy_report::concurrency::build_concurrency_plan_json;
use unsloppy_report::organize::{
    FalsePositiveFilter, FindingFilter, GroupBy, build_facets_summary_json, build_organized_json,
};
use unsloppy_report::render::{render_check_with_options, render_gate_human};
use unsloppy_report::render_opts::{
    RenderOptions, Verbosity, finding_to_json, parse_output_format, shape_top_level_json,
};
use unsloppy_schema::types::{Lang, OutputFormat, Phase, Severity, Status};

use crate::params::{
    AiSyncParams, BatchScriptParams, CheckParams, CrateContextParams, CwdParams, GateParams,
    HooksInstallParams, InitParams, InspectParams, RulesParams, SelftestParams, TimingsParams,
};
pub use crate::tools_extra::ToolCallResult;
use crate::tools_extra::{
    parse_and_render_inspect_diff, parse_and_render_inspect_single, render_deps_report,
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
            Err(err) => param_err_result(&err),
        },
        "unsloppy_check" => match parse_params::<CheckParams>(args) {
            Ok(p) => run_check_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_gate" => match parse_params::<GateParams>(args) {
            Ok(p) => run_gate_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_inspect" => match parse_params::<InspectParams>(args) {
            Ok(p) => run_inspect_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_waive" => waive_blocked_result(),
        "unsloppy_deps" => match parse_params::<CwdParams>(args) {
            Ok(p) => run_deps_tool(&cwd_path(p.cwd.as_deref())),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_ai_sync" => match parse_params::<AiSyncParams>(args) {
            Ok(p) => run_ai_sync_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_review_copy" => run_review_copy_tool(packs, cli_helps),
        "unsloppy_selftest" => match parse_params::<SelftestParams>(args) {
            Ok(p) => run_selftest_tool(p, packs),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_crate_context" => match parse_params::<CrateContextParams>(args) {
            Ok(p) => run_crate_context_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_dsm" => match parse_params::<CwdParams>(args) {
            Ok(p) => run_dsm_tool(&cwd_path(p.cwd.as_deref())),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_timings" => match parse_params::<TimingsParams>(args) {
            Ok(p) => run_timings_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_rules" => match parse_params::<RulesParams>(args) {
            Ok(p) => run_rules_tool(p, packs),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_init" => match parse_params::<InitParams>(args) {
            Ok(p) => run_init_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_hooks_install" => match parse_params::<HooksInstallParams>(args) {
            Ok(p) => run_hooks_install_tool(&cwd_path(p.cwd.as_deref()), p),
            Err(err) => param_err_result(&err),
        },
        "unsloppy_batch_script" => match parse_params::<BatchScriptParams>(args) {
            Ok(p) => run_batch_script_tool(&cwd_path(p.cwd.as_deref()), p, packs),
            Err(err) => param_err_result(&err),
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
) -> Result<T, serde_json::Error> {
    let Some(map) = args else {
        return Ok(T::default());
    };
    serde_json::from_value(Value::Object(map.clone()))
}

fn param_err_result(err: &serde_json::Error) -> ToolCallResult {
    err_result(format!("Invalid MCP tool parameters: {err}"))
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
            let mut next_actions = Vec::new();
            if rep.summary.errors > 0 || rep.summary.warnings > 0 {
                next_actions.push(
                    "Fix reported findings bottom-up per file and re-run `unsloppy_check(changed=true, strict=true)`."
                        .to_string(),
                );
                if batch_hints_json
                    .as_array()
                    .is_some_and(|arr| !arr.is_empty())
                {
                    next_actions.push(
                        "Call `unsloppy_batch_script` for multi-file mechanical cleanup waves."
                            .to_string(),
                    );
                }
            } else {
                next_actions
                    .push("Clean static audit; proceed to `unsloppy_gate` before PR.".to_string());
            }
            let raw_structured = json!({
                "files_scanned": rep.summary.files_scanned,
                "errors": rep.summary.errors,
                "warnings": rep.summary.warnings,
                "waived_count": rep.summary.waived_count,
                "score": rep.summary.score,
                "duration_ms": rep.summary.duration_ms,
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
                "next_actions": next_actions,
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
        None => Verbosity::Verbose,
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
                "Unknown `format` value '{raw}'. Supported: agent, human, json, jsonl, md, tsv, compact, sarif, github."
            )
        })?,
        None => OutputFormat::Agent,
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
            parse_and_render_inspect_diff(&base_raw, &head_raw)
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
            match fs::read_to_string(root.join(rel)) {
                Ok(raw) => parse_and_render_inspect_single(rel, &raw),
                Err(err) => err_result(format!(
                    "Could not inspect receipt '{rel}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
                )),
            }
        }
    }
}

pub(crate) fn run_deps_tool(root: &Path) -> ToolCallResult {
    match analyze_cargo_lock(root) {
        Ok(rep) => render_deps_report(rep),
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
    rule_sets.push(unsloppy_scan::rules::CORE_RULES);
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
