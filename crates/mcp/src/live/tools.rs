//! Execution handlers for the live diagnostic MCP tools (`unsloppy_live_*`).

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use unsloppy_engine::pack::LanguagePack;

use super::analyzer::LiveDiagnostic;
use super::fixes::suggest_fixes;
use super::params::{
    BufferOverlayAction, LiveCheckBufferParams, LiveDiagnosticsParams, LiveSuggestFixParams,
    LiveWatchAction, LiveWatchParams,
};
use super::state::{LiveDiagnosticsQuery, LiveWorkspace};
use super::state_resources::WatchState;
pub(crate) use super::tools_hover::run_live_hover_rule_tool;
use super::watcher::{LiveWatcherController, notify_subscribed_resources};
use crate::tools_extra::ToolCallResult;

fn live_err(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}

/// Evaluates an unsaved draft buffer completely in memory and returns diagnostics, delta vs disk,
/// cursor highlights, and optional quick-fix proposals.
pub(crate) async fn run_live_check_buffer_tool(
    root: &Path,
    params: LiveCheckBufferParams,
    workspace: &LiveWorkspace,
    packs: Arc<[&'static dyn LanguagePack]>,
) -> ToolCallResult {
    if params.path.trim().is_empty() {
        return live_err("`path` is required for `unsloppy_live_check_buffer`.".to_string());
    }
    let action = match params.action.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match BufferOverlayAction::parse(raw) {
            Some(act) => act,
            None => {
                return live_err(format!(
                    "Unknown `action` '{raw}'. Expected: open, change, save, or close."
                ));
            }
        },
        None => BufferOverlayAction::Change,
    };

    let root_buf = root.to_path_buf();
    let path_owned = params.path;
    let content_owned = params.content;
    let ws = workspace.clone();
    let check_res = tokio::task::spawn_blocking(move || {
        let out = ws.check_buffer(&root_buf, &path_owned, &content_owned, action, &packs)?;
        let fixes = params.include_fixes.then(|| {
            suggest_fixes(
                &out.path,
                &content_owned,
                &out.diagnostics,
                params.cursor_line,
                None,
            )
        });
        Ok::<_, super::state::LiveWorkspaceError>((out, fixes))
    })
    .await;

    let (outcome, fixes) = match check_res {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => return live_err(format!("Live buffer check failed: {err}")),
        Err(err) => return live_err(format!("Live buffer worker panicked: {err}")),
    };

    if !outcome.changed_uris.is_empty()
        && let Err(err) = notify_subscribed_resources(workspace, &outcome.changed_uris).await
    {
        let _closed = err.to_string();
    }

    let cursor_diagnostics: Vec<LiveDiagnostic> = match params.cursor_line {
        Some(line) => outcome
            .diagnostics
            .iter()
            .filter(|d| d.line == line)
            .cloned()
            .collect(),
        None => Vec::new(),
    };

    let errors = outcome.diagnostics.iter().filter(|d| d.is_error()).count();
    let warnings = outcome.diagnostics.len().saturating_sub(errors);
    let mut text = format!(
        "Live buffer `{}`: {}E {}W (new: {}, resolved: {}, unchanged: {}, cache_hit: {}, {}ms)\n",
        outcome.path,
        errors,
        warnings,
        outcome.delta.newly_introduced.len(),
        outcome.delta.resolved.len(),
        outcome.delta.unchanged.len(),
        outcome.cache_hit,
        outcome.elapsed_ms
    );
    for diag in &outcome.diagnostics {
        let _ = writeln!(
            text,
            "  [{}:{}] [{}] {}: {}",
            diag.line, diag.col, diag.severity, diag.rule_id, diag.message
        );
    }

    let mut payload = json!({
        "path": outcome.path,
        "overlay_active": outcome.overlay_active,
        "cache_hit": outcome.cache_hit,
        "elapsed_ms": outcome.elapsed_ms,
        "errors": errors,
        "warnings": warnings,
        "diagnostics": outcome.diagnostics,
        "cursor_diagnostics": cursor_diagnostics,
        "delta": outcome.delta,
    });
    if let Some(ref proposals) = fixes
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("fixes".to_string(), json!(proposals));
    }

    ToolCallResult {
        text,
        is_error: false,
        structured: Some(payload),
    }
}

/// Queries the persistent live diagnostic workspace, incrementally reparsing only stale files.
pub(crate) async fn run_live_diagnostics_tool(
    root: &Path,
    params: LiveDiagnosticsParams,
    workspace: &LiveWorkspace,
    packs: Arc<[&'static dyn LanguagePack]>,
) -> ToolCallResult {
    if let Some(ref sev) = params.severity
        && !sev.trim().is_empty()
        && !matches!(
            sev.trim().to_ascii_lowercase().as_str(),
            "error" | "warning"
        )
    {
        return live_err(format!(
            "Unknown `severity` '{sev}'. Expected: error or warning."
        ));
    }
    let query = LiveDiagnosticsQuery {
        path: params.path,
        line_start: params.line_start,
        line_end: params.line_end,
        severity: params.severity,
        rule_id: params.rule_id,
        changed_only: params.changed_only,
        max_diagnostics: params.max_diagnostics.unwrap_or(100),
    };
    let root_buf = root.to_path_buf();
    let ws = workspace.clone();
    let res =
        tokio::task::spawn_blocking(move || ws.query_diagnostics(&root_buf, &query, &packs)).await;

    let out = match res {
        Ok(Ok(o)) => o,
        Ok(Err(err)) => return live_err(format!("Live diagnostics query failed: {err}")),
        Err(err) => return live_err(format!("Live diagnostics worker panicked: {err}")),
    };

    let mut text = format!(
        "Live diagnostics: {}E {}W ({}/{} shown, cache_hits: {}, reparsed: {}, overlays: {}, {}ms)\n",
        out.errors,
        out.warnings,
        out.diagnostics.len(),
        out.total_diagnostics,
        out.cache_hits,
        out.reparsed_files,
        out.dirty_overlays.len(),
        out.elapsed_ms
    );
    for diag in &out.diagnostics {
        let _ = writeln!(
            text,
            "  {}:{}:{} [{}] {}: {}",
            diag.file, diag.line, diag.col, diag.severity, diag.rule_id, diag.message
        );
    }

    let structured = json!({
        "total_diagnostics": out.total_diagnostics,
        "shown_diagnostics": out.diagnostics.len(),
        "errors": out.errors,
        "warnings": out.warnings,
        "cache_hits": out.cache_hits,
        "reparsed_files": out.reparsed_files,
        "dirty_overlays": out.dirty_overlays,
        "elapsed_ms": out.elapsed_ms,
        "diagnostics": out.diagnostics,
    });
    ToolCallResult {
        text,
        is_error: false,
        structured: Some(structured),
    }
}

/// Generates non-destructive AST-backed structured quick-fix edit proposals for a file or buffer.
pub(crate) async fn run_live_suggest_fix_tool(
    root: &Path,
    params: LiveSuggestFixParams,
    workspace: &LiveWorkspace,
    packs: Arc<[&'static dyn LanguagePack]>,
) -> ToolCallResult {
    if params.path.trim().is_empty() {
        return live_err("`path` is required for `unsloppy_live_suggest_fix`.".to_string());
    }
    let root_buf = root.to_path_buf();
    let ws = workspace.clone();
    let path_owned = params.path;
    let content_opt = params.content;
    let line_filter = params.line;
    let rule_filter = params.rule_id;

    let res = tokio::task::spawn_blocking(move || {
        let (rel, text, diags, _) =
            ws.resolve_file_for_inspection(&root_buf, &path_owned, content_opt.as_deref(), &packs)?;
        let proposals = suggest_fixes(&rel, &text, &diags, line_filter, rule_filter.as_deref());
        Ok::<_, super::state::LiveWorkspaceError>((rel, proposals))
    })
    .await;

    let (rel, proposals) = match res {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => return live_err(format!("Live fix suggestion failed: {err}")),
        Err(err) => return live_err(format!("Live fix worker panicked: {err}")),
    };

    let mut text = format!(
        "Suggested {} quick-fix proposal(s) for `{rel}`:\n",
        proposals.len()
    );
    for prop in &proposals {
        let _ = writeln!(
            text,
            "  L{}-{} [{}] {} ({:?}): {}",
            prop.start_line,
            prop.end_line,
            prop.rule_id,
            prop.title,
            prop.confidence,
            prop.rationale
        );
    }
    let structured = json!({
        "path": rel,
        "total_proposals": proposals.len(),
        "proposals": proposals,
    });
    ToolCallResult {
        text,
        is_error: false,
        structured: Some(structured),
    }
}

/// Starts, stops, refreshes, or inspects the background live diagnostic workspace watcher.
pub(crate) async fn run_live_watch_tool(
    root: &Path,
    params: LiveWatchParams,
    workspace: &LiveWorkspace,
    watcher: &LiveWatcherController,
    packs: Arc<[&'static dyn LanguagePack]>,
) -> ToolCallResult {
    let action = match params.action.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => match LiveWatchAction::parse(raw) {
            Some(act) => act,
            None => {
                return live_err(format!(
                    "Unknown watch action '{raw}'. Expected: start, stop, refresh, or status."
                ));
            }
        },
        None => LiveWatchAction::Status,
    };

    match action {
        LiveWatchAction::Start => {
            if let Err(err) = refresh_workspace_async(root, workspace, Arc::clone(&packs)).await {
                return live_err(err);
            }
            let _ = watcher.start(
                root.to_path_buf(),
                packs,
                workspace.clone(),
                params.poll_interval_ms,
            );
        }
        LiveWatchAction::Stop => {
            watcher.stop();
        }
        LiveWatchAction::Refresh => {
            if let Err(err) = refresh_workspace_async(root, workspace, packs).await {
                return live_err(err);
            }
        }
        LiveWatchAction::Status => {}
    }

    let (watching, active_root, poll_ms) = watcher.status(root);
    let watch_state = if watching {
        WatchState::Watching
    } else {
        WatchState::Stopped
    };
    let ws_status = workspace.clone();
    let status_res = tokio::task::spawn_blocking(move || {
        ws_status.watch_status_json(&active_root, watch_state, poll_ms)
    })
    .await;
    let structured = match status_res {
        Ok(Ok(val)) => val,
        Ok(Err(err)) => return live_err(format!("Live watcher status failed: {err}")),
        Err(err) => return live_err(format!("Live watcher status worker panicked: {err}")),
    };
    let text = format!(
        "Live watcher: watching={watching}, root={}, watched_files={}, warm_cache={}, dirty_overlays={}, errors={}, warnings={}\n",
        structured["root"].as_str().unwrap_or("."),
        structured["watched_files"].as_u64().unwrap_or(0),
        structured["warm_cache_entries"].as_u64().unwrap_or(0),
        structured["dirty_overlays"].as_array().map_or(0, Vec::len),
        structured["total_errors"].as_u64().unwrap_or(0),
        structured["total_warnings"].as_u64().unwrap_or(0),
    );
    ToolCallResult {
        text,
        is_error: false,
        structured: Some(structured),
    }
}

async fn refresh_workspace_async(
    root: &Path,
    workspace: &LiveWorkspace,
    packs: Arc<[&'static dyn LanguagePack]>,
) -> Result<(), String> {
    let root_buf = root.to_path_buf();
    let ws_ref = workspace.clone();
    let res = tokio::task::spawn_blocking(move || {
        ws_ref.refresh_workspace_incremental(&root_buf, &packs)
    })
    .await;
    match res {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(err)) => Err(format!("Live workspace refresh failed: {err}")),
        Err(err) => Err(format!("Live workspace refresh worker panicked: {err}")),
    }
}
