//! Hover-rule policy assembly and `unsloppy_live_hover_rule` execution handler.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use unsloppy_engine::pack::LanguagePack;
use unsloppy_lang_rust::crate_context::build_crate_context;
use unsloppy_scan::rules::CORE_RULES;
use unsloppy_schema::types::{RepoConfig, RuleSpec};

use super::analyzer::LiveDiagnostic;
use super::params::LiveHoverRuleParams;
use super::state::LiveWorkspace;
use crate::tools_extra::ToolCallResult;

fn hover_err(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}

/// Inspects active diagnostics, catalog rule specs, `Cargo.toml` lint posture, and `clippy.toml`
/// thresholds at a specific file and cursor line (LSP hover diagnostics).
pub(crate) async fn run_live_hover_rule_tool(
    root: &Path,
    params: LiveHoverRuleParams,
    workspace: &LiveWorkspace,
    packs: Arc<[&'static dyn LanguagePack]>,
) -> ToolCallResult {
    if params.path.trim().is_empty() || params.line == 0 {
        return hover_err(
            "`path` and 1-based `line` (>= 1) are required for `unsloppy_live_hover_rule`."
                .to_string(),
        );
    }
    let root_buf = root.to_path_buf();
    let ws = workspace.clone();
    let path_owned = params.path.clone();
    let content_opt = params.content.clone();
    let cursor_line = params.line;

    let res = tokio::task::spawn_blocking(move || {
        let (rel, _text, diags, config) =
            ws.resolve_file_for_inspection(&root_buf, &path_owned, content_opt.as_deref(), &packs)?;
        let active: Vec<LiveDiagnostic> = diags
            .into_iter()
            .filter(|d| d.line == cursor_line || (cursor_line == 1 && d.line == 1))
            .collect();
        let specs = lookup_rule_specs(&active, &packs);
        let policy = build_hover_policy(&root_buf, &rel, &config);
        Ok::<_, super::state::LiveWorkspaceError>((rel, active, specs, policy))
    })
    .await;

    let (rel, active, specs, policy) = match res {
        Ok(Ok(tuple)) => tuple,
        Ok(Err(err)) => return hover_err(format!("Live hover failed: {err}")),
        Err(err) => return hover_err(format!("Live hover worker panicked: {err}")),
    };

    let mut guidance = Vec::new();
    let mut active_rows = Vec::with_capacity(active.len());
    for diag in &active {
        let spec = specs.iter().find(|s| s.id == diag.rule_id);
        let barrierlab = if spec.is_none() {
            unsloppy_scan::rules::lookup_barrierlab_rule_info(&diag.rule_id)
        } else {
            None
        };
        let summary = spec
            .map(|s| s.summary)
            .or(barrierlab.as_ref().map(|b| b.summary.as_str()))
            .unwrap_or(diag.message.as_str());
        guidance.push(format!("{}: {}", diag.rule_id, diag.fix));
        active_rows.push(json!({
            "rule_id": diag.rule_id,
            "severity": diag.severity,
            "line": diag.line,
            "col": diag.col,
            "message": diag.message,
            "summary": summary,
            "why": diag.why,
            "fix": diag.fix,
            "snippet": diag.snippet,
        }));
    }

    let mut text = format!(
        "Hover `{rel}:{cursor_line}`: {} active diagnostic(s)\n",
        active_rows.len()
    );
    for g in &guidance {
        let _ = writeln!(text, "  - {g}");
    }
    let structured = json!({
        "path": rel,
        "line": cursor_line,
        "active_diagnostics": active_rows,
        "policy": policy,
        "guidance": guidance,
    });
    ToolCallResult {
        text,
        is_error: false,
        structured: Some(structured),
    }
}

fn lookup_rule_specs<'a>(
    active: &[LiveDiagnostic],
    packs: &[&'a dyn LanguagePack],
) -> Vec<&'a RuleSpec> {
    let mut found = Vec::new();
    for diag in active {
        if let Some(spec) = CORE_RULES.iter().find(|r| r.id == diag.rule_id) {
            found.push(spec);
            continue;
        }
        for pack in packs {
            if let Some(spec) = pack.rules().iter().find(|r| r.id == diag.rule_id) {
                found.push(spec);
                break;
            }
        }
    }
    found
}

fn build_hover_policy(root: &Path, rel_path: &str, config: &RepoConfig) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        "max_prod_file_lines".to_string(),
        json!(config.max_prod_file_lines),
    );
    map.insert("max_fn_lines".to_string(), json!(config.max_fn_lines));
    map.insert("disabled_rules".to_string(), json!(config.disabled_rules));

    let matching_exceptions: Vec<Value> = config
        .exceptions
        .iter()
        .filter(|ex| {
            ex.paths.iter().any(|p| {
                rel_path == p || unsloppy_scan::workspace_roots::path_glob_matches(p, rel_path)
            })
        })
        .map(|ex| {
            json!({
                "rule": ex.rule,
                "reason": ex.reason,
                "expires_on": ex.expires_on,
            })
        })
        .collect();
    map.insert(
        "matching_exceptions".to_string(),
        json!(matching_exceptions),
    );

    if let Ok(ctx) = build_crate_context(root) {
        map.insert(
            "cargo_lints".to_string(),
            json!({
                "edition": ctx.edition,
                "rust_version": ctx.rust_version,
                "toolchain_channel": ctx.policy.toolchain_channel,
                "resolver": ctx.policy.resolver,
            }),
        );
    }
    if let Ok(cargo_raw) = fs::read_to_string(root.join("Cargo.toml"))
        && let Ok(parsed) = cargo_raw.parse::<toml::Table>()
        && let Some(lints) = parsed
            .get("workspace")
            .and_then(|w| w.get("lints"))
            .or_else(|| parsed.get("lints"))
    {
        map.insert("manifest_lints".to_string(), json!(lints));
    }
    if let Ok(clippy_raw) = fs::read_to_string(root.join("clippy.toml"))
        && let Ok(parsed) = clippy_raw.parse::<toml::Table>()
    {
        map.insert("clippy_toml".to_string(), json!(parsed));
    }
    map
}
