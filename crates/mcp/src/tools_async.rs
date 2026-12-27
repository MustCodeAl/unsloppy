//! Async `tokio::fs` MCP tool handlers for file-reading tools (`unsloppy_inspect`,
//! `unsloppy_deps`, and `unsloppy_timings`), sharing pure parsers/renderers with sync `execute_tool`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt as _;
use unsloppy_lang_rust::deps::parse_cargo_lock_text;
use unsloppy_lang_rust::timings::analyze_build_timings;
use unsloppy_schema::config::env_flag;
use unsloppy_store::{StoredRun, UnsloppyStore, repo_db_path};

use crate::params::{InspectParams, TimingsParams};
use crate::tools_extra::{
    ToolCallResult, parse_and_render_inspect_diff, parse_and_render_inspect_single,
    parse_and_render_timings, render_deps_report, render_timings_report,
};

const RECENT_RUNS_LIMIT: usize = 10;

#[derive(Deserialize)]
struct RootWorkspaceDoc {
    workspace: Option<WorkspaceSection>,
}

#[derive(Deserialize)]
struct WorkspaceSection {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

#[derive(Deserialize)]
struct FeatureManifestDoc {
    package: Option<FeaturePkg>,
    features: Option<BTreeMap<String, toml::Value>>,
}

#[derive(Deserialize)]
struct FeaturePkg {
    name: Option<String>,
}

/// Async `tokio::fs` handler for `unsloppy_inspect`.
pub(crate) async fn run_inspect_tool_async(root: &Path, params: InspectParams) -> ToolCallResult {
    let base = params.base.as_deref().filter(|s| !s.trim().is_empty());
    let head = params.head.as_deref().filter(|s| !s.trim().is_empty());
    match (base, head) {
        (Some(b), Some(h)) => {
            let (base_res, head_res) = tokio::join!(
                tokio::fs::read_to_string(root.join(b)),
                tokio::fs::read_to_string(root.join(h)),
            );
            let base_raw = match base_res {
                Ok(s) => s,
                Err(err) => {
                    return err_out(format!(
                        "Could not read base receipt '{b}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
                    ));
                }
            };
            let head_raw = match head_res {
                Ok(s) => s,
                Err(err) => {
                    return err_out(format!(
                        "Could not read head receipt '{h}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
                    ));
                }
            };
            parse_and_render_inspect_diff(&base_raw, &head_raw)
        }
        (Some(_), None) | (None, Some(_)) => err_out(
            "Both `base` and `head` receipt paths are required to diff receipts; omit both to inspect a single `receipt`."
                .to_string(),
        ),
        (None, None) => inspect_single_async(root, params.receipt).await,
    }
}

async fn inspect_single_async(root: &Path, explicit_receipt: Option<String>) -> ToolCallResult {
    if let Some(rel) = explicit_receipt.filter(|s| !s.trim().is_empty()) {
        return inspect_receipt_file_async(root, &rel).await;
    }

    let primary = root.join(".unsloppy/receipt.json");
    let legacy = root.join(".deslop/receipt.json");
    let (has_primary, has_legacy) = tokio::join!(is_file_async(&primary), is_file_async(&legacy));

    if has_primary {
        return inspect_receipt_file_async(root, ".unsloppy/receipt.json").await;
    }
    if has_legacy {
        return inspect_receipt_file_async(root, ".deslop/receipt.json").await;
    }

    if let Some(store) = open_existing_store(root).await
        && let Ok(Some(raw)) = store.latest_gate_receipt_json().await
    {
        let mut out = parse_and_render_inspect_single("unsloppy-store:latest", &raw);
        if !out.is_error {
            if let Some(Value::Object(map)) = out.structured.as_mut() {
                map.insert("source".to_string(), json!("store"));
            }
            if let Ok(runs) = store.recent_runs(RECENT_RUNS_LIMIT).await {
                attach_recent_runs(&mut out, &runs);
            }
        }
        return out;
    }

    err_out(
        "Could not inspect receipt '.unsloppy/receipt.json': No receipt file exists and no gate receipt was found in the Turso store. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
            .to_string(),
    )
}

async fn inspect_receipt_file_async(root: &Path, rel: &str) -> ToolCallResult {
    let mut out = match tokio::fs::read_to_string(root.join(rel)).await {
        Ok(raw) => parse_and_render_inspect_single(rel, &raw),
        Err(err) => err_out(format!(
            "Could not inspect receipt '{rel}': {err}. Generate a receipt first with `unsloppy_gate` (`receipt` parameter)."
        )),
    };
    if !out.is_error
        && let Some(store) = open_existing_store(root).await
        && let Ok(runs) = store.recent_runs(RECENT_RUNS_LIMIT).await
    {
        attach_recent_runs(&mut out, &runs);
    }
    out
}

async fn open_existing_store(root: &Path) -> Option<UnsloppyStore> {
    let db_path = repo_db_path(root);
    if !is_file_async(&db_path).await {
        return None;
    }
    UnsloppyStore::open_for_repo(root).await.ok()
}

fn attach_recent_runs(out: &mut ToolCallResult, runs: &[StoredRun]) {
    if runs.is_empty() {
        return;
    }
    let Some(Value::Object(map)) = out.structured.as_mut() else {
        return;
    };
    let history: Vec<Value> = runs
        .iter()
        .map(|run| {
            json!({
                "id": run.id,
                "created_at": run.created_at,
                "scope": run.scope,
                "verdict": run.verdict,
                "score": run.score,
                "errors": run.errors,
                "warnings": run.warnings,
                "waived": run.waived,
                "files_scanned": run.files_scanned,
                "duration_ms": run.duration_ms,
                "git_sha": run.git_sha,
                "tainted": run.tainted,
                "has_receipt": run.receipt_json.is_some(),
            })
        })
        .collect();
    map.insert("recent_runs".to_string(), Value::Array(history));
}

/// Async `tokio::fs` handler for `unsloppy_deps`.
pub(crate) async fn run_deps_tool_async(root: &Path) -> ToolCallResult {
    let lock_path = root.join("Cargo.lock");
    let raw = match tokio::fs::read_to_string(&lock_path).await {
        Ok(s) => s,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return err_out(format!(
                "No 'Cargo.lock' found at '{}'. Run `cargo generate-lockfile` or `cargo check` first.",
                lock_path.display()
            ));
        }
        Err(err) => {
            return err_out(format!(
                "Could not read '{}': {err}. Fix file permissions and retry.",
                lock_path.display()
            ));
        }
    };
    if let Err(err) = toml::from_str::<toml::Value>(&raw) {
        return err_out(format!(
            "Invalid Cargo.lock TOML syntax: {err}. Regenerate it with `cargo generate-lockfile` or resolve conflict markers."
        ));
    }
    let mut rep = parse_cargo_lock_text(&raw);
    rep.declared_features = collect_workspace_features_async(root).await;
    render_deps_report(rep)
}

/// Async `tokio::fs` handler for `unsloppy_timings`, falling back to `spawn_blocking` only when
/// `cargo metadata` subprocess discovery is needed for a non-standard target directory.
pub(crate) async fn run_timings_tool_async(root: &Path, params: TimingsParams) -> ToolCallResult {
    if let Some(raw_file) = params.file.as_deref().filter(|s| !s.trim().is_empty()) {
        let candidate = PathBuf::from(raw_file);
        let html_path = if candidate.is_absolute()
            || is_file_async(&candidate).await
            || !is_file_async(&root.join(&candidate)).await
        {
            candidate
        } else {
            root.join(&candidate)
        };
        return read_and_render_timings_async(root, &html_path).await;
    }

    if let Some(latest) = find_latest_timing_html_async(root).await {
        return read_and_render_timings_async(root, &latest).await;
    }

    let root_owned = root.to_path_buf();
    match tokio::task::spawn_blocking(move || analyze_build_timings(&root_owned, None)).await {
        Ok(Ok(rep)) => render_timings_report(rep),
        Ok(Err(err)) => err_out(format!("Timings analysis failed: {err}")),
        Err(err) => err_out(format!("Timings worker panicked: {err}")),
    }
}

async fn read_and_render_timings_async(root: &Path, html_path: &Path) -> ToolCallResult {
    let lock_path = root.join("Cargo.lock");
    let (html_res, lock_res) = tokio::join!(
        tokio::fs::read_to_string(html_path),
        tokio::fs::read_to_string(&lock_path),
    );
    let html_raw = match html_res {
        Ok(s) => s,
        Err(err) => {
            return err_out(format!(
                "Timings analysis failed: Could not read timing report '{}': {err}.",
                html_path.display()
            ));
        }
    };
    parse_and_render_timings(html_path, &html_raw, lock_res.ok().as_deref())
}

async fn find_latest_timing_html_async(root: &Path) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env_dir) = std::env::var("CARGO_TARGET_DIR") {
        dirs.push(PathBuf::from(env_dir).join("cargo-timings"));
    }
    dirs.push(root.join("target/cargo-timings"));

    let mut newest: Option<(SystemTime, PathBuf)> = None;
    for dir in dirs {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => {
                debug_mcp_io(&format!("read timing dir '{}'", dir.display()), &err).await;
                continue;
            }
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let p = entry.path();
            let is_timing = p
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("cargo-timing") && n.ends_with(".html"));
            if !is_timing {
                continue;
            }
            let modified = entry
                .metadata()
                .await
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if newest.as_ref().is_none_or(|(prev, _)| modified > *prev) {
                newest = Some((modified, p));
            }
        }
    }
    newest.map(|(_, path)| path)
}

async fn collect_workspace_features_async(root: &Path) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let root_manifest = root.join("Cargo.toml");
    let root_raw = read_optional_manifest_async(&root_manifest).await;
    if let Some(ref raw) = root_raw
        && let Some((name, feats)) = parse_manifest_features(raw)
        && !feats.is_empty()
    {
        out.insert(name, feats);
    }

    let member_dirs = workspace_member_dirs_async(root, root_raw.as_deref()).await;
    for dir in member_dirs {
        let manifest = dir.join("Cargo.toml");
        let Some(raw) = read_optional_manifest_async(&manifest).await else {
            continue;
        };
        if let Some((name, feats)) = parse_manifest_features(&raw)
            && !feats.is_empty()
        {
            out.insert(name, feats);
        }
    }
    out
}

async fn workspace_member_dirs_async(root: &Path, root_raw: Option<&str>) -> Vec<PathBuf> {
    if let Some(raw) = root_raw
        && let Ok(doc) = toml::from_str::<RootWorkspaceDoc>(raw)
        && let Some(ws) = doc.workspace
        && !ws.members.is_empty()
    {
        let mut excluded = BTreeSet::new();
        for pat in &ws.exclude {
            for dir in expand_member_pattern_async(root, pat).await {
                excluded.insert(dir);
            }
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for pat in &ws.members {
            for dir in expand_member_pattern_async(root, pat).await {
                if !excluded.contains(&dir)
                    && is_file_async(&dir.join("Cargo.toml")).await
                    && seen.insert(dir.clone())
                {
                    out.push(dir);
                }
            }
        }
        out.sort();
        return out;
    }

    let mut dirs = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(root.join("crates")).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let p = entry.path();
            if is_file_async(&p.join("Cargo.toml")).await {
                dirs.push(p);
            }
        }
    }
    dirs.sort();
    dirs
}

async fn expand_member_pattern_async(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let clean = pattern.trim().trim_end_matches('/');
    if clean.is_empty() {
        return Vec::new();
    }
    if clean == "*" {
        return list_child_dirs_async(root).await;
    }
    if let Some(prefix) = clean.strip_suffix("/*") {
        let base = if prefix.is_empty() {
            root.to_path_buf()
        } else {
            root.join(prefix)
        };
        return list_child_dirs_async(&base).await;
    }
    vec![root.join(clean)]
}

async fn list_child_dirs_async(base: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(base).await else {
        return dirs;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.metadata().await.is_ok_and(|m| m.is_dir()) {
            dirs.push(entry.path());
        }
    }
    dirs
}

async fn is_file_async(path: &Path) -> bool {
    tokio::fs::metadata(path).await.is_ok_and(|m| m.is_file())
}

fn parse_manifest_features(raw: &str) -> Option<(String, Vec<String>)> {
    let parsed = toml::from_str::<FeatureManifestDoc>(raw).ok()?;
    let name = parsed.package?.name?;
    let feats: Vec<String> = parsed.features.unwrap_or_default().into_keys().collect();
    Some((name, feats))
}

async fn read_optional_manifest_async(path: &Path) -> Option<String> {
    match tokio::fs::read_to_string(path).await {
        Ok(raw) => Some(raw),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            debug_mcp_io(&format!("read manifest '{}'", path.display()), &err).await;
            None
        }
    }
}

async fn debug_mcp_io(context: &str, err: &std::io::Error) {
    if env_flag("DEBUG_STORE") {
        let mut stderr = tokio::io::stderr();
        if stderr
            .write_all(format!("unsloppy-mcp: {context}: {err}\n").as_bytes())
            .await
            .is_err()
        {
            // Ignore secondary stderr write failures while logging optional debug context.
        }
    }
}

fn err_out(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}
