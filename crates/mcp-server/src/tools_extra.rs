//! Extended MCP tool handlers (`unsloppy_dsm`, `unsloppy_timings`, `unsloppy_rules`, `unsloppy_init`,
//! `unsloppy_hooks_install`, and `unsloppy_batch_script`) plus the shared `ToolCallResult` response type.

use std::path::Path;

use ai_harness::hooks::{HookMode, HookProvider, install_hooks};
use core_contract::config::load_repo_config;
use core_contract::types::{Lang, RuleSpec};
use core_receipt::batch_script::{
    BatchScriptFalsePositives, BatchScriptFormat, BatchScriptOptions, BatchScriptScope,
    generate_batch_script,
};
use core_runner::pack::LanguagePack;
use core_runner::runner::{ApplyMode, CheckOptions, ScanScope, run_check, run_init};
use core_scanner::dsm::{build_dsm, load_workspace_graph};
use core_scanner::rules::CORE_RULES;
use pack_rust::timings::analyze_build_timings;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Value, json};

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

pub(crate) fn run_timings_tool(root: &Path, params: TimingsParams) -> ToolCallResult {
    let file = params
        .file
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    match analyze_build_timings(root, file) {
        Ok(rep) => {
            let text = rep.render_human();
            let structured = rep.into_json_value();
            ToolCallResult {
                text,
                is_error: false,
                structured: Some(structured),
            }
        }
        Err(err) => err_out(format!("Timings analysis failed: {err}")),
    }
}

pub(crate) fn run_rules_tool(params: RulesParams, packs: &[&dyn LanguagePack]) -> ToolCallResult {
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
        text.push_str(&format!(
            "- {} [{} / {}]: {}\n  Why: {}\n  Fix: {}\n",
            r.id,
            r.lang.as_str(),
            r.default_severity.as_str(),
            r.summary,
            r.why,
            r.fix
        ));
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
    params: InitParams,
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
                    text.push_str(&format!(
                        "  [{:<6}] {:<30} — {}\n",
                        a.disposition, a.rel_path, a.purpose
                    ));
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

pub(crate) fn run_hooks_install_tool(root: &Path, params: HooksInstallParams) -> ToolCallResult {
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

fn err_out(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}
